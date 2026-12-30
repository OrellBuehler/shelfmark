package app.shelfmark.library

import app.cash.sqldelight.driver.native.NativeSqliteDriver
import app.shelfmark.library.db.Database
import kotlinx.cinterop.UnsafeNumber
import platform.Foundation.NSDiacriticInsensitiveSearch
import platform.Foundation.NSLocale
import platform.Foundation.NSString
import platform.Foundation.NSTimeZone
import platform.Foundation.countryCode
import platform.Foundation.currentLocale
import platform.Foundation.localTimeZone
import platform.Foundation.secondsFromGMT
import platform.Foundation.stringByFoldingWithOptions

@OptIn(UnsafeNumber::class)
@Suppress("CAST_NEVER_SUCCEEDS")
internal actual fun String.folded() = (this as NSString).stringByFoldingWithOptions(NSDiacriticInsensitiveSearch, locale = null).lowercase()

internal fun openDatabase() = NativeSqliteDriver(Database.Schema, "library.db")

internal fun country() =
    NSLocale.currentLocale.countryCode
        ?.lowercase()
        .orEmpty()

@OptIn(UnsafeNumber::class)
internal fun offset() = NSTimeZone.localTimeZone.secondsFromGMT.toInt() / 60
