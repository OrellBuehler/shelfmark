package app.shelfmark.library

import io.ktor.client.HttpClient
import io.ktor.client.engine.darwin.Darwin
import platform.WatchKit.WKInterfaceDevice

const val DOWNLOADS = "downloads"

fun openCatalog(
    vault: Vault,
    books: String,
    covers: String,
) = Catalog(
    driver = openDatabase(),
    http = HttpClient(Darwin) { shelfmark("Shelfmark for Apple Watch") },
    vault = vault,
    books = books,
    covers = covers,
    phone = "App on ${WKInterfaceDevice.currentDevice().name}",
    country = country(),
    offset = ::offset,
    courier = WatchCourier(books),
)
