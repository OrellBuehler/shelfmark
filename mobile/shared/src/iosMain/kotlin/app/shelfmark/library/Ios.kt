package app.shelfmark.library

import app.cash.sqldelight.driver.native.NativeSqliteDriver
import app.shelfmark.library.db.Database
import io.ktor.client.HttpClient
import io.ktor.client.engine.darwin.Darwin
import platform.Foundation.NSDiacriticInsensitiveSearch
import platform.Foundation.NSLocale
import platform.Foundation.NSString
import platform.Foundation.NSTimeZone
import platform.Foundation.countryCode
import platform.Foundation.currentLocale
import platform.Foundation.localTimeZone
import platform.Foundation.secondsFromGMT
import platform.Foundation.stringByFoldingWithOptions
import platform.UIKit.UIDevice

@Suppress("CAST_NEVER_SUCCEEDS")
internal actual fun String.folded() = (this as NSString).stringByFoldingWithOptions(NSDiacriticInsensitiveSearch, locale = null).lowercase()

fun openCatalog(
    vault: Vault,
    books: String,
    covers: String,
    unmetered: () -> Boolean,
) = Catalog(
    driver = NativeSqliteDriver(Database.Schema, "library.db"),
    http = HttpClient(Darwin) { shelfmark("Shelfmark for iPhone") },
    vault = vault,
    books = books,
    covers = covers,
    phone = "App on ${UIDevice.currentDevice.name}",
    country =
        NSLocale.currentLocale.countryCode
            ?.lowercase()
            .orEmpty(),
    offset = { (NSTimeZone.localTimeZone.secondsFromGMT / 60).toInt() },
    unmetered = unmetered,
)
