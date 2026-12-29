package app.shelfmark.library

import io.ktor.client.HttpClient
import io.ktor.client.engine.darwin.Darwin
import platform.UIKit.UIDevice

fun openCatalog(
    vault: Vault,
    books: String,
    covers: String,
    unmetered: () -> Boolean,
) = Catalog(
    driver = openDatabase(),
    http = HttpClient(Darwin) { shelfmark("Shelfmark for iPhone") },
    vault = vault,
    books = books,
    covers = covers,
    phone = "App on ${UIDevice.currentDevice.name}",
    country = country(),
    offset = ::offset,
    unmetered = unmetered,
)
