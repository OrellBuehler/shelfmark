package app.shelfmark.library

import android.content.Context
import android.net.ConnectivityManager
import android.os.Build
import app.cash.sqldelight.driver.android.AndroidSqliteDriver
import app.shelfmark.library.db.Database
import io.ktor.client.HttpClient
import io.ktor.client.engine.okhttp.OkHttp
import java.text.Normalizer
import java.util.Locale
import java.util.TimeZone

private val marks = Regex("\\p{Mn}+")

internal actual fun String.folded() = Normalizer.normalize(this, Normalizer.Form.NFD).replace(marks, "").lowercase()

fun openCatalog(
    context: Context,
    vault: Vault,
) = Catalog(
    driver = AndroidSqliteDriver(Database.Schema, context, "library.db"),
    http = HttpClient(OkHttp) { shelfmark("Shelfmark for Android") },
    vault = vault,
    books = context.filesDir.resolve("books").path,
    covers = context.cacheDir.resolve("covers").path,
    phone = "App on ${Build.MODEL}",
    country = Locale.getDefault().country.lowercase(),
    offset = { TimeZone.getDefault().getOffset(System.currentTimeMillis()) / 60_000 },
    unmetered = {
        context
            .getSystemService(
                ConnectivityManager::class.java,
            ).let { it.activeNetwork != null && !it.isActiveNetworkMetered }
    },
)
