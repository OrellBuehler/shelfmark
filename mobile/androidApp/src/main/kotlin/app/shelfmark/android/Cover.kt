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
) {
    val image = remember(entry.id, entry.lastModified, width) { CoverImage(entry, width) }
    var missing by remember(image) { mutableStateOf(!entry.hasCover) }
    Box(
        modifier
            .aspectRatio(2f / 3)
            .clip(RoundedCornerShape(8.dp))
            .background(Color(entry.paint))
            .clearAndSetSemantics {},
    ) {
        if (missing) {
            Column(Modifier.fillMaxSize().padding(10.dp), Arrangement.SpaceBetween) {
                Text(
                    entry.title,
                    color = Color.White,
                    fontFamily = FontFamily.Serif,
                    overflow = TextOverflow.Ellipsis,
                    maxLines = 4,
                    style = MaterialTheme.typography.titleMedium,
                )
                Text(
                    entry.byline,
                    color = Color.White.copy(alpha = 0.8f),
                    overflow = TextOverflow.Ellipsis,
                    maxLines = 2,
                    style = MaterialTheme.typography.labelSmall,
                )
            }
        }
        if (entry.hasCover) {
            AsyncImage(
                image,
                null,
                Modifier.fillMaxSize(),
                onSuccess = { missing = false },
                onError = { missing = true },
                contentScale = ContentScale.Crop,
            )
        }
    }
}
