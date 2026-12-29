package app.shelfmark.library

fun versionProblem(
    app: String,
    server: String,
): String? {
    val (own, other) = listOf(app, server).map { version -> version.split('.').map { it.toIntOrNull() ?: 0 } }
    val difference = own.zip(other) { a, b -> a.compareTo(b) }.firstOrNull { it != 0 } ?: own.size.compareTo(other.size)
    return when {
        app == server -> null
        difference > 0 -> "Your server is older than the app, so some things may not work. Update the server to $app."
        else -> "Your app is older than the server. Update the app to $server."
    }
}
