package app.shelfmark.android

import android.Manifest
import android.app.AlarmManager
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.os.Build
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts.RequestPermission
import androidx.compose.foundation.layout.Column
import androidx.compose.material3.SnackbarHostState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import app.shelfmark.library.Catalog
import app.shelfmark.library.DailyReminder
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import java.time.LocalTime
import java.time.ZonedDateTime

private const val CHANNEL = "reminder"

fun Context.schedule(reminder: DailyReminder) {
    val alarms = getSystemService(AlarmManager::class.java)
    val intent = Intent(this, ReminderReceiver::class.java)
    val ring = PendingIntent.getBroadcast(this, 0, intent, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
    if (!reminder.on) return alarms.cancel(ring)
    val now = ZonedDateTime.now()
    val today = now.with(LocalTime.of(reminder.minute / 60, reminder.minute % 60))
    val next = if (today > now) today else today.plusDays(1)
    alarms.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, next.toInstant().toEpochMilli(), ring)
}

class ReminderReceiver : BroadcastReceiver() {
    override fun onReceive(
        context: Context,
        intent: Intent,
    ) {
        val catalog = (context.applicationContext as ShelfmarkApp).catalog
        context.schedule(catalog.reminder.value)
        if (intent.action != null || !catalog.reminder.value.on) return
        val result = goAsync()
        MainScope().launch(Dispatchers.Default) {
            withTimeoutOrNull(8_000) { catalog.missed() }?.let { context.remind(it) }
            result.finish()
        }
    }
}

private fun Context.remind(text: String) {
    val manager = NotificationManagerCompat.from(this)
    if (!manager.areNotificationsEnabled()) return
    val channel = NotificationChannel(CHANNEL, getString(R.string.reminder), NotificationManager.IMPORTANCE_DEFAULT)
    manager.createNotificationChannel(channel)
    val open = PendingIntent.getActivity(this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
    val notification =
        NotificationCompat
            .Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.ic_library)
            .setContentTitle(getString(R.string.time_to_read))
            .setContentText(text)
            .setContentIntent(open)
            .setAutoCancel(true)
            .build()
    try {
        manager.notify(1, notification)
    } catch (_: SecurityException) {
    }
}

@Composable
fun ReminderSetting(
    catalog: Catalog,
    snackbar: SnackbarHostState,
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val reminder by catalog.reminder.collectAsState()
    val refused = stringResource(R.string.reminder_refused)
    val change = { next: DailyReminder ->
        if (!next.on || NotificationManagerCompat.from(context).areNotificationsEnabled()) {
            catalog.setReminder(next)
        } else {
            scope.launch { snackbar.showSnackbar(refused) }
        }
    }
    val ask = rememberLauncherForActivityResult(RequestPermission()) { change(reminder.copy(on = true)) }
    Column {
        Setting(stringResource(R.string.reminder), stringResource(R.string.reminder_hint), reminder.on) { on ->
            if (on && Build.VERSION.SDK_INT >= 33) ask.launch(Manifest.permission.POST_NOTIFICATIONS) else change(reminder.copy(on = on))
        }
        if (reminder.on) TimeButton(R.string.reminder_at, reminder.minute) { change(reminder.copy(minute = it)) }
    }
}
