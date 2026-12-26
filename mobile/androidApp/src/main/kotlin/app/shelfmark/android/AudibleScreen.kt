package app.shelfmark.android

import android.annotation.SuppressLint
import android.graphics.Bitmap
import android.text.format.DateUtils
import android.view.ViewGroup.LayoutParams
import android.webkit.CookieManager
import android.webkit.WebResourceRequest
import android.webkit.WebStorage
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.Button
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.net.toUri
import app.shelfmark.library.Audible
import app.shelfmark.library.AudibleAccount
import app.shelfmark.library.AudibleFolder
import app.shelfmark.library.AudibleFolders
import app.shelfmark.library.AudibleStatus
import app.shelfmark.library.Catalog
import app.shelfmark.library.Entry
import app.shelfmark.library.Market
import app.shelfmark.library.SignIn
import app.shelfmark.library.matching

@Composable
fun AudibleScreen(
    catalog: Catalog,
    onTitles: () -> Unit,
    onFolders: () -> Unit,
    onBack: () -> Unit,
) {
    val audible = catalog.audible
    val snackbar = remember { SnackbarHostState() }
    val change = rememberTelling(snackbar)
    val account by catalog.account.collectAsState()
    val status by audible.status.collectAsState()
    val folders by audible.folders.collectAsState()
    val signIn by audible.signInPage.collectAsState()
    val syncing by audible.syncing.stage.collectAsState()
    val purchases by catalog.purchases.collectAsState()
    var removes by remember { mutableStateOf<AudibleAccount?>(null) }
    var disconnects by remember { mutableStateOf(false) }
    val isAdmin = account?.isAdmin == true

    signIn?.let { sheet ->
        AudibleSignIn(
            sheet,
            onDone = { change { audible.finish(it) } },
            onCancel = {
                change {
                    audible.cancelSignIn()
                    null
                }
            },
        )
        return
    }
    SettingsPage(stringResource(R.string.audible), snackbar, onBack, load = audible::load, loaded = status != null) {
        val now = status ?: return@SettingsPage
        if (!now.isConnected) {
            item {
                Block {
                    Text(stringResource(R.string.audible_intro), Modifier.padding(bottom = 8.dp))
                    SignInStart(audible, true) { change { audible.signIn(it) } }
                }
            }
            return@SettingsPage
        }
        now.error?.let { item { Block { Text(it, color = MaterialTheme.colorScheme.error) } } }
        item {
            Block {
                Muted(now.facts)
                Doing(audible.syncing)
                if (syncing == null) Sync(now, audible::sync)
                if (purchases.isNotEmpty()) {
                    Way(stringResource(R.string.titles_to_add, purchases.size), onClick = onTitles)
                }
            }
        }
        folders?.let { item { DownloadFolder(it, isAdmin, onFolders) { folder -> change { audible.choose(folder) } } } }
        item {
            Block {
                Heading(stringResource(R.string.accounts))
                now.accounts.forEach { account -> AccountRow(account, syncing == null) { removes = account } }
                SignInStart(audible, false) { change { audible.signIn(it) } }
            }
        }
        item {
            TextButton({ disconnects = true }, enabled = syncing == null) {
                Text(stringResource(R.string.disconnect), color = MaterialTheme.colorScheme.error)
            }
        }
    }
    removes?.let { account ->
        Confirm(account.removal, stringResource(R.string.remove), { change { audible.remove(account) } }) { removes = null }
    }
    status?.takeIf { disconnects }?.let {
        Confirm(it.disconnecting, stringResource(R.string.disconnect), { change { audible.disconnect() } }) { disconnects = false }
    }
}

@Composable
private fun Sync(
    status: AudibleStatus,
    onSync: () -> Unit,
) {
    Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
        val synced = status.synced?.let { DateUtils.getRelativeTimeSpanString(it).toString() }
        Muted(if (synced == null) stringResource(R.string.never_synced) else stringResource(R.string.synced, synced), Modifier.weight(1f))
        OutlinedButton(onSync, enabled = status.error == null) { Text(stringResource(R.string.sync_now)) }
    }
}

@Composable
private fun AccountRow(
    account: AudibleAccount,
    enabled: Boolean,
    onRemove: () -> Unit,
) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f)) {
            Text(account.name, overflow = TextOverflow.Ellipsis, maxLines = 1)
            Muted(account.facts)
            account.problem?.let { Text(it, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall) }
        }
        TextButton(onRemove, enabled = enabled) { Text(stringResource(R.string.remove)) }
    }
}

@Composable
private fun SignInStart(
    audible: Audible,
    isFirst: Boolean,
    onSignIn: (Market) -> Unit,
) {
    var market by rememberSaveable { mutableStateOf(audible.market) }
    var choosing by remember { mutableStateOf(false) }
    if (!isFirst) Muted(stringResource(R.string.add_account_hint), Modifier.padding(top = 12.dp))
    Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
        Box(Modifier.weight(1f)) {
            FilterChip(
                selected = false,
                onClick = { choosing = true },
                label = { Text(market.site) },
                trailingIcon = { Icon(painterResource(R.drawable.ic_down), null, Modifier.size(16.dp)) },
            )
            DropdownMenu(choosing, onDismissRequest = { choosing = false }) {
                Market.entries.forEach {
                    DropdownMenuItem(
                        text = {
                            Column {
                                Text(it.label)
                                Muted(it.site)
                            }
                        },
                        onClick = {
                            choosing = false
                            market = it
                        },
                        trailingIcon = { if (it == market) Icon(painterResource(R.drawable.ic_check), null) },
                    )
                }
            }
        }
        if (isFirst) {
            Button({ onSignIn(market) }) { Text(stringResource(R.string.sign_in)) }
        } else {
            OutlinedButton({ onSignIn(market) }) { Text(stringResource(R.string.sign_in)) }
        }
    }
}

@Composable
private fun DownloadFolder(
    folders: AudibleFolders,
    isAdmin: Boolean,
    onFolders: () -> Unit,
    onChoose: (AudibleFolder) -> Unit,
) {
    val problem = folders.problem(isAdmin)
    Block {
        Heading(stringResource(R.string.download_folder))
        folders.chosen?.let { Muted(it.path) }
        problem?.let { Text(it, Modifier.padding(vertical = 4.dp)) }
        if (isAdmin && folders.choices.size > 1) {
            folders.choices.forEach { choice -> Choice(choice.label, choice == folders.chosen) { onChoose(choice) } }
        }
        if (isAdmin && problem != null) Way(stringResource(R.string.audio_folders), onClick = onFolders)
    }
}

@Composable
fun TitlesScreen(
    catalog: Catalog,
    onBack: () -> Unit,
) {
    val audible = catalog.audible
    val snackbar = remember { SnackbarHostState() }
    val account by catalog.account.collectAsState()
    val purchases by catalog.purchases.collectAsState()
    val folders by audible.folders.collectAsState()
    val waiting by audible.waiting.collectAsState()
    val failed by audible.failed.collectAsState()
    var search by rememberSaveable { mutableStateOf("") }
    val shown = remember(purchases, search) { purchases.matching(search) }
    val problem = folders?.problem(account?.isAdmin == true)

    SettingsPage(
        stringResource(R.string.audible),
        snackbar,
        onBack,
        bar = { SearchField(search, stringResource(R.string.search)) { search = it } },
    ) {
        item {
            Column(Modifier.fillMaxWidth()) {
                problem?.let { Text(it, color = MaterialTheme.colorScheme.error) }
                Doing(audible.adding, audible::stopAdding)
            }
        }
        items(shown, { it.id }) { title ->
            Purchase(title, title.audiobookId in waiting, title.audiobookId?.let(failed::get), problem == null) {
                audible.add(listOf(title))
            }
        }
        if (shown.isEmpty()) {
            item { Remark(stringResource(if (search.isEmpty()) R.string.all_added else R.string.nothing_found)) }
        }
    }
}

@Composable
private fun Purchase(
    title: Entry,
    waits: Boolean,
    problem: String?,
    enabled: Boolean,
    onAdd: () -> Unit,
) {
    Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
        Cover(title, Modifier.width(52.dp), titled = false)
        Column(Modifier.weight(1f)) {
            Text(title.title, overflow = TextOverflow.Ellipsis, maxLines = 2)
            Muted(title.byline)
            if (problem != null && !waits) {
                Text(problem, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall)
            }
        }
        if (waits) {
            Muted(stringResource(R.string.adding))
        } else {
            TextButton(onAdd, enabled = enabled) { Text(stringResource(R.string.add)) }
        }
    }
}

@SuppressLint("SetJavaScriptEnabled")
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun AudibleSignIn(
    signIn: SignIn,
    onDone: (String) -> Unit,
    onCancel: () -> Unit,
) {
    var site by remember {
        mutableStateOf(
            signIn.url
                .toUri()
                .host
                .orEmpty(),
        )
    }
    var loading by remember { mutableStateOf(true) }
    var over by remember { mutableStateOf(false) }
    val done = { address: String ->
        val lands = signIn.isDone(address)
        if (lands && !over) {
            over = true
            onDone(address)
        }
        lands
    }
    BackHandler(onBack = onCancel)
    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text(site, overflow = TextOverflow.Ellipsis, maxLines = 1) },
                navigationIcon = {
                    IconButton(onCancel) { Icon(painterResource(R.drawable.ic_clear), stringResource(R.string.cancel)) }
                },
            )
        },
    ) { padding ->
        Box(Modifier.padding(padding).imePadding().fillMaxSize()) {
            AndroidView(
                factory = { context ->
                    WebView(context).apply {
                        layoutParams = LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.MATCH_PARENT)
                        settings.javaScriptEnabled = true
                        settings.domStorageEnabled = true
                        webViewClient =
                            object : WebViewClient() {
                                override fun shouldOverrideUrlLoading(
                                    view: WebView,
                                    request: WebResourceRequest,
                                ) = request.isForMainFrame && done(request.url.toString())

                                override fun onPageStarted(
                                    view: WebView,
                                    url: String,
                                    favicon: Bitmap?,
                                ) {
                                    if (done(url)) return view.stopLoading()
                                    site = url.toUri().host.orEmpty()
                                    loading = true
                                }

                                override fun onPageFinished(
                                    view: WebView,
                                    url: String,
                                ) {
                                    loading = false
                                }
                            }
                        forget { loadUrl(signIn.url) }
                    }
                },
                modifier = Modifier.fillMaxSize(),
                onRelease = {
                    it.destroy()
                    forget()
                },
            )
            if (loading) LinearProgressIndicator(Modifier.fillMaxWidth())
        }
    }
}

private fun forget(after: () -> Unit = {}) {
    WebStorage.getInstance().deleteAllData()
    CookieManager.getInstance().removeAllCookies { after() }
}
