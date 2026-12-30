package app.shelfmark.android

import android.app.Application
import android.content.Context
import androidx.core.content.edit
import app.shelfmark.library.Vault
import app.shelfmark.library.openCatalog
import coil3.ImageLoader
import coil3.PlatformContext
import coil3.SingletonImageLoader
import coil3.request.crossfade
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.launch

class ShelfmarkApp :
    Application(),
    SingletonImageLoader.Factory {
    val catalog by lazy { openCatalog(this, PhoneVault(this)) }
    val library by lazy { Library(this, catalog) }
    val widgets by lazy { Widgets(this, catalog) }

    override fun onCreate() {
        super.onCreate()
        MainScope().launch { catalog.reminder.collect { schedule(it) } }
        widgets.follow()
    }

    override fun newImageLoader(context: PlatformContext) =
        ImageLoader
            .Builder(context)
            .components {
                add(CoverKeyer)
                add(CoverFetcher.Factory(catalog))
            }.crossfade(true)
            .build()
}

private class PhoneVault(
    context: Context,
) : Vault {
    private val file = context.getSharedPreferences("account", Context.MODE_PRIVATE)

    override fun load() = file.getString(KEY, null)

    override fun save(text: String?) = file.edit { putString(KEY, text) }

    private companion object {
        const val KEY = "account"
    }
}
