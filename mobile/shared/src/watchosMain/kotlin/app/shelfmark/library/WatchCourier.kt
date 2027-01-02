package app.shelfmark.library

import kotlinx.cinterop.ExperimentalForeignApi
import kotlinx.cinterop.UnsafeNumber
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.io.files.Path
import kotlinx.io.files.SystemFileSystem
import platform.Foundation.NSError
import platform.Foundation.NSFileManager
import platform.Foundation.NSFileSystemFreeSize
import platform.Foundation.NSHTTPCookieAcceptPolicy
import platform.Foundation.NSHTTPURLResponse
import platform.Foundation.NSMutableURLRequest
import platform.Foundation.NSURL
import platform.Foundation.NSURLErrorBackgroundTaskCancelledReasonKey
import platform.Foundation.NSURLErrorCancelled
import platform.Foundation.NSURLErrorCancelledReasonUserForceQuitApplication
import platform.Foundation.NSURLSession
import platform.Foundation.NSURLSessionConfiguration
import platform.Foundation.NSURLSessionDownloadDelegateProtocol
import platform.Foundation.NSURLSessionDownloadTask
import platform.Foundation.NSURLSessionTask
import platform.Foundation.NSURLSessionTaskStateRunning
import platform.Foundation.setValue
import platform.darwin.NSObject
import kotlin.coroutines.resume
import kotlin.time.Duration.Companion.seconds

private val UNWRITABLE = -3007L..-3000L

private data class Trip(
    val bytes: Long = 0,
    val over: Boolean = false,
    val problem: Problem? = null,
)

@OptIn(ExperimentalForeignApi::class, UnsafeNumber::class)
internal class WatchCourier(
    private val folder: String,
) : Courier {
    private val trips = MutableStateFlow(emptyMap<String, Trip>())
    private var settled = false

    private val driver =
        object : NSObject(), NSURLSessionDownloadDelegateProtocol {
            override fun URLSession(
                session: NSURLSession,
                downloadTask: NSURLSessionDownloadTask,
                didFinishDownloadingToURL: NSURL,
            ) = arrived(downloadTask, didFinishDownloadingToURL.path.orEmpty())

            override fun URLSession(
                session: NSURLSession,
                downloadTask: NSURLSessionDownloadTask,
                didWriteData: Long,
                totalBytesWritten: Long,
                totalBytesExpectedToWrite: Long,
            ) = note(downloadTask, Trip(totalBytesWritten))

            override fun URLSession(
                session: NSURLSession,
                task: NSURLSessionTask,
                didCompleteWithError: NSError?,
            ) {
                didCompleteWithError?.let { failed(task, it) }
            }
        }

    private val session =
        NSURLSession.sessionWithConfiguration(
            NSURLSessionConfiguration.backgroundSessionConfigurationWithIdentifier(DOWNLOADS).apply {
                sessionSendsLaunchEvents = true
                discretionary = false
                HTTPShouldSetCookies = false
                HTTPCookieAcceptPolicy = NSHTTPCookieAcceptPolicy.NSHTTPCookieAcceptPolicyNever
            },
            driver,
            null,
        )

    override suspend fun bring(
        pieces: List<Piece>,
        cookie: String,
        onProgress: (Long) -> Unit,
    ) {
        if (!settled) delay(1.seconds)
        settled = true
        val missing = pieces.filter { !SystemFileSystem.exists(Path(folder, it.name)) }
        val there = pieces.sumOf { it.size } - missing.sumOf { it.size }
        val underway = tasks().filter { it.state == NSURLSessionTaskStateRunning }.mapNotNull { it.name }
        for (piece in missing) {
            if (piece.name in underway) continue
            trips.update { it - piece.name }
            val request = NSMutableURLRequest(NSURL(string = piece.url))
            request.setValue(cookie, forHTTPHeaderField = "Cookie")
            val task = session.downloadTaskWithRequest(request)
            task.taskDescription = "${piece.size} ${piece.name}"
            task.countOfBytesClientExpectsToReceive = piece.size
            task.resume()
        }
        trips
            .map { all -> missing.map { all[it.name] ?: Trip() } }
            .first { found ->
                found.firstNotNullOfOrNull { it.problem }?.let { throw Refused(it) }
                onProgress(there + found.sumOf { it.bytes })
                found.all { it.over }
            }
    }

    override fun forget(prefix: String) =
        session.getAllTasksWithCompletionHandler { tasks ->
            for (task in tasks.orEmpty().filterIsInstance<NSURLSessionTask>()) {
                if (task.name?.startsWith(prefix) == true) task.cancel()
            }
        }

    override fun room() =
        (NSFileManager.defaultManager.attributesOfFileSystemForPath(folder, null)?.get(NSFileSystemFreeSize) as? Number)?.toLong()

    private suspend fun tasks(): List<NSURLSessionTask> =
        suspendCancellableCoroutine { waiting ->
            session.getAllTasksWithCompletionHandler { waiting.resume(it.orEmpty().filterIsInstance<NSURLSessionTask>()) }
        }

    private val NSURLSessionTask.size get() = taskDescription?.substringBefore(' ')?.toLongOrNull()
    private val NSURLSessionTask.name get() = taskDescription?.substringAfter(' ')

    private fun note(
        task: NSURLSessionTask,
        trip: Trip,
    ) {
        val name = task.name ?: return
        trips.update { it + (name to trip) }
    }

    private fun arrived(
        task: NSURLSessionTask,
        path: String,
    ) {
        val name = task.name ?: return
        val status = (task.response as? NSHTTPURLResponse)?.statusCode?.toInt()
        val size = SystemFileSystem.metadataOrNull(Path(path))?.size ?: 0
        val problem =
            when {
                status == 401 -> Problem.SignedOut
                status != 200 || size != task.size -> Problem.Failed
                else -> null
            }
        if (problem == null) SystemFileSystem.atomicMove(Path(path), Path(folder, name))
        note(task, Trip(size, over = problem == null, problem))
    }

    private fun failed(
        task: NSURLSessionTask,
        error: NSError,
    ) {
        val reason = error.userInfo[NSURLErrorBackgroundTaskCancelledReasonKey] as? Number
        val dropped = reason == null || reason.toLong() == NSURLErrorCancelledReasonUserForceQuitApplication.toLong()
        if (error.code.toLong() == NSURLErrorCancelled.toLong() && dropped) return
        note(task, Trip(problem = if (reason == null && error.code.toLong() !in UNWRITABLE) Problem.Unreachable else Problem.Failed))
    }
}
