package app.shelfmark.android

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.shelfmark.library.Catalog
import app.shelfmark.library.Entry
import app.shelfmark.library.Match
import app.shelfmark.library.Tip
import coil3.ImageLoader
import coil3.compose.AsyncImage
import coil3.decode.DataSource
import coil3.decode.ImageSource
import coil3.fetch.FetchResult
import coil3.fetch.Fetcher
import coil3.fetch.SourceFetchResult
import coil3.key.Keyer
import coil3.request.Options
import okio.FileSystem
import okio.Path.Companion.toPath

data class CoverImage(
    val entry: Entry,
    val width: Int,
)

object CoverKeyer : Keyer<CoverImage> {
    override fun key(
        data: CoverImage,
        options: Options,
    ) = "cover ${data.entry.id} ${data.entry.lastModified} ${data.width}"
}

class CoverFetcher(
    private val catalog: Catalog,
    private val image: CoverImage,
) : Fetcher {
    override suspend fun fetch(): FetchResult? =
        catalog.cover(image.entry, image.width)?.let {
            SourceFetchResult(ImageSource(it.toPath(), FileSystem.SYSTEM), null, DataSource.DISK)
        }

    class Factory(
        private val catalog: Catalog,
    ) : Fetcher.Factory<CoverImage> {
        override fun create(
            data: CoverImage,
            options: Options,
            imageLoader: ImageLoader,
        ) = CoverFetcher(catalog, data)
    }
}

@Composable
fun Cover(
    entry: Entry,
    modifier: Modifier = Modifier,
    width: Int = 400,
    titled: Boolean = true,
) {
    val image = remember(entry.id, entry.lastModified, width) { if (entry.pictured) CoverImage(entry, width) else null }
    Cover(image, entry.title, entry.byline, entry.paint, modifier, whole = entry.isAudiobook, titled)
}

@Composable
fun Cover(
    tip: Tip,
    modifier: Modifier = Modifier,
) = Cover(tip.coverUrl, tip.title, tip.byline, tip.paint, modifier, whole = tip.isAudiobook)

@Composable
fun Cover(
    match: Match,
    modifier: Modifier = Modifier,
) = Cover(match.coverUrl, match.title, match.byline, match.paint, modifier)

@Composable
fun Cover(
    image: Any?,
    title: String,
    byline: String,
    paint: Long,
    modifier: Modifier,
    whole: Boolean = false,
    titled: Boolean = true,
) {
    var missing by remember(image) { mutableStateOf(image == null) }
    Box(
        modifier
            .aspectRatio(2f / 3)
            .clip(RoundedCornerShape(8.dp))
            .background(Color(paint))
            .clearAndSetSemantics {},
    ) {
        if (missing && titled) {
            Column(Modifier.fillMaxSize().padding(10.dp), Arrangement.SpaceBetween) {
                Text(
                    title,
                    color = Color.White,
                    fontFamily = FontFamily.Serif,
                    overflow = TextOverflow.Ellipsis,
                    maxLines = 4,
                    style = MaterialTheme.typography.titleMedium,
                )
                Text(
                    byline,
                    color = Color.White.copy(alpha = 0.8f),
                    overflow = TextOverflow.Ellipsis,
                    maxLines = 2,
                    style = MaterialTheme.typography.labelSmall,
                )
            }
        }
        if (image != null) {
            AsyncImage(
                image,
                null,
                Modifier.fillMaxSize(),
                onSuccess = { missing = it.result.image.width < 2 },
                onError = { missing = true },
                contentScale = if (whole) ContentScale.Fit else ContentScale.Crop,
            )
        }
    }
}
