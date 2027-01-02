package app.shelfmark.library

internal class Piece(
    val url: String,
    val name: String,
    val size: Long,
)

internal interface Courier {
    suspend fun bring(
        pieces: List<Piece>,
        cookie: String,
        onProgress: (Long) -> Unit,
    )

    fun forget(prefix: String)

    fun room(): Long?
}
