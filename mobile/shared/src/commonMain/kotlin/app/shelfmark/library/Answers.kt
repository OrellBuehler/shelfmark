package app.shelfmark.library

import app.shelfmark.api.models.Account
import app.shelfmark.api.models.AudioBrief
import app.shelfmark.api.models.AudiobookInfo
import app.shelfmark.api.models.Book
import app.shelfmark.api.models.BookPassage
import app.shelfmark.api.models.BookSummary
import app.shelfmark.api.models.DeviceFiles
import app.shelfmark.api.models.DeviceTarget
import app.shelfmark.api.models.DiscoverCountry
import app.shelfmark.api.models.DiscoverItem
import app.shelfmark.api.models.DiscoverItemInput
import app.shelfmark.api.models.DiscoverLink
import app.shelfmark.api.models.DiscoverMark
import app.shelfmark.api.models.DownloadTarget
import app.shelfmark.api.models.EntryKind
import app.shelfmark.api.models.InsideBook
import app.shelfmark.api.models.InsideBooks
import app.shelfmark.api.models.JobEvent
import app.shelfmark.api.models.KindleStatus
import app.shelfmark.api.models.LoginStart
import app.shelfmark.api.models.QueueRow
import app.shelfmark.api.models.ReadingStats
import app.shelfmark.api.models.RootInfo
import app.shelfmark.api.models.SendRules
import app.shelfmark.api.models.ShelfInfo
import app.shelfmark.api.models.SourceResult
import app.shelfmark.api.models.UserRole
import app.shelfmark.reader.Place
import app.shelfmark.api.models.Achieved as Reached
import app.shelfmark.api.models.AudibleStatus as Audibles
import app.shelfmark.api.models.Directory as Folders
import app.shelfmark.api.models.SignIn as Session

internal fun BookSummary.entry() =
    Entry(
        id = id,
        title = title,
        sort = sort,
        authors = authors,
        authorSort = authorSort,
        series = series,
        seriesIndex = seriesIndex,
        tags = tags,
        publisher = publisher,
        rating = rating,
        formats = formats,
        languages = languages,
        hasCover = hasCover,
        size = size,
        timestamp = timestamp,
        pubdate = pubdate,
        lastModified = lastModified,
        myRating = myRating,
        audiobookId = audiobookId,
        audio = audio?.audio(),
        status = status?.value,
    )

private fun AudioBrief.audio() = Audio(narrators, durationMs, size, hasCover, state.value)

internal fun Book.draft() =
    draft(title, authors, series, seriesIndex, tags, publisher, pubdate, languages, identifiers, comments, null, hasCover)

internal fun SourceResult.match() =
    Match(
        source,
        with(metadata) {
            draft(title, authors, series, seriesIndex, tags, publisher, pubdate, languages, identifiers, comments, coverUrl, false)
        },
    )

internal fun ReadingStats.stats() =
    Stats(
        seconds = seconds,
        pages = pages,
        streak = streak.toInt(),
        longestStreak = longestStreak.toInt(),
        goalStreak = goalStreak.toInt(),
        today = today,
        days = days.map { Day(it.day, it.seconds, it.pages, it.met, it.listened ?: 0) },
        goals = goals,
        progress = with(progress) { Achieved(today.amount(), week.amount(), month.amount(), year.amount()) },
        months = months.map { MonthRead(it.month, it.seconds, it.pages, it.days, it.listened ?: 0) },
        devices = devices.map { DeviceRead(it.device, it.seconds, it.pages) },
        years = years.map { YearRead(it.year.toInt(), it.seconds, it.pages, it.days, it.books, it.listened ?: 0) },
        finished = finished.map { Finished(it.bookId, it.title, it.authors, it.date) },
        books = books.map { BookRead(it.bookId, it.title, it.seconds, it.pages) },
        listened = listened ?: 0,
        audiobooks = audiobooks.orEmpty().map { AudiobookHeard(it.audiobookId, it.title, it.listened) },
    )

private fun Reached.amount() = Amount(seconds, pages ?: 0, days ?: 0, books ?: 0)

internal fun InsideBooks.passages(search: String) = Passages(search, books.map { it.volume() }, closest, more, left.toInt(), unread.toInt())

private fun InsideBook.volume() = Volume(book.entry(), passages.map { it.passage(format) }, format)

private fun BookPassage.passage(format: String) =
    Passage(
        quote =
            Quote(
                place = with(locator.locations) { Place(locator.href, progression, totalProgression ?: progression) },
                before = locator.text.before,
                text = locator.text.highlight,
                after = "",
                chapter = chapter,
            ),
        before = before,
        text = text,
        after = after,
        page = locator.href.takeIf { format == PDF }?.toIntOrNull(),
    )

internal fun DiscoverCountry.country() = Country(code, name)

internal fun ShelfInfo.idea() = Idea(id, title, group, reason)

internal fun DiscoverItem.tip() =
    Tip(
        key = key.orEmpty(),
        title = title.orEmpty(),
        kind = kind.value,
        authors = authors,
        narrators = narrators,
        series = series,
        seriesIndex = seriesIndex,
        year = year,
        description = description,
        coverUrl = coverUrl,
        rating = rating,
        ratingCount = ratingCount,
        subjects = subjects,
        language = language,
        isbn = isbn,
        asin = asin,
        url = url,
        links = links.map { Shop(it.label, it.url) },
        gutenbergId = gutenbergId,
        owned = owned,
        mark = mark?.value,
    )

internal fun Tip.item() =
    DiscoverItemInput(
        key = key,
        kind = EntryKind.decode(kind),
        title = title,
        authors = authors,
        narrators = narrators,
        series = series,
        seriesIndex = seriesIndex,
        year = year,
        description = description,
        coverUrl = coverUrl,
        rating = rating,
        ratingCount = ratingCount,
        subjects = subjects,
        language = language,
        isbn = isbn,
        asin = asin,
        url = url,
        links = links.map { DiscoverLink(it.label, it.url) },
        gutenbergId = gutenbergId,
        owned = owned,
        mark = DiscoverMark.decode(mark),
    )

internal fun KindleStatus.fleet() =
    Fleet(
        email = email?.let { Mailbox(it.address, it.auto, it.rules?.rules()) },
        devices = devices.map { it.reader() },
        queue = queue.map { it.parcel() },
    )

private fun QueueRow.parcel() = Parcel(target, bookId, title, queued, delivered, error, onDevice, removing, authors)

private fun SendRules.rules() = Rules(match.map { Rule(it.field.value, it.value) }, keep)

private fun DeviceTarget.reader() =
    EReader(
        target = target,
        name = name,
        kind = kind,
        lastSeen = lastSeen,
        state = state?.let { Condition(it.battery, it.charging, it.model, it.free, it.total) },
        auto = auto,
        rules = rules?.rules(),
        removeFinished = removeFinished,
        files = files?.toInt(),
        lastSync = lastSync?.let { Visit(it.ok, it.received, it.removed, it.failed, it.error) },
    )

internal fun DeviceFiles.found() =
    files.map {
        DeviceFile(it.path, it.size, it.title, it.authors, it.bookId, it.bookTitle, it.source, it.unlinked, it.removing)
    }

internal fun AudiobookInfo.audiobook() =
    Audiobook(
        id = id,
        durationMs = durationMs,
        files = files.map { Audiobook.File(it.relPath, it.kind, it.size, it.durationMs, it.title) },
        chapters = chapters.map { Audiobook.Chapter(it.title, it.startMs) },
        description = description,
    )

internal fun JobEvent.step() =
    Step(
        isEnd = event != JobEvent.Event.progress,
        phase = phase.orEmpty(),
        done = done ?: 0,
        total = total ?: 0,
        current = current,
        item = item ?: 1,
        items = items ?: 1,
        result = result,
        message = message,
    )

internal fun Audibles.status() =
    AudibleStatus(
        source = source,
        accounts = accounts.map { AudibleAccount(it.key, it.name, it.email, it.locale, it.problem) },
        error = error,
        lastSync = lastSync,
        titles = titles,
        notDownloaded = notDownloaded,
    )

internal fun LoginStart.page() = SignIn(id, url, landing)

internal fun DownloadTarget.folders() = AudibleFolders(rootId, choices.map { AudibleFolder(it.rootId, it.label, it.path, it.available) })

internal fun RootInfo.folder() =
    AudioFolder(
        id = id,
        path = path,
        inLibrary = inLibrary,
        managed = managed,
        label = label,
        enabled = enabled,
        lastScan = lastScan,
        lastScanOk = lastScanOk,
        audiobooks = audiobooks,
        missing = missing,
        available = available,
    )

internal fun Folders.directory() = Directory(path, parent, dirs.map { Directory.Place(it.name, it.path) })

internal fun Session.login() = Login(id, lastSeen, agent, current)

internal fun Account.member() = Member(id, name, role == UserRole.admin, disabled, hasPassword)
