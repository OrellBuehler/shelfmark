package app.shelfmark.android

import android.text.format.DateUtils
import androidx.activity.compose.BackHandler
import androidx.compose.animation.Crossfade
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedSecureTextField
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.autofill.ContentType
import androidx.compose.ui.autofill.contentType
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.shelfmark.library.Catalog
import app.shelfmark.library.Errand
import app.shelfmark.library.Fact
import app.shelfmark.library.Login
import app.shelfmark.library.Member
import app.shelfmark.library.People
import app.shelfmark.library.passwordProblem
import app.shelfmark.library.versionProblem
import kotlinx.coroutines.launch

private enum class Area { All, Appearance, Reader, Downloads, Logins, Audible, Titles, Folders, Users }

@Composable
fun SettingsScreen(
    catalog: Catalog,
    onSignIn: () -> Unit,
    onBack: () -> Unit,
) {
    var topic by rememberSaveable { mutableStateOf(Area.All) }
    val back = {
        when (topic) {
            Area.All -> onBack()
            Area.Titles -> topic = Area.Audible
            else -> topic = Area.All
        }
    }
    BackHandler(onBack = back)
    Crossfade(topic) { shown ->
        when (shown) {
            Area.All -> AllSettings(catalog, { topic = it }, onSignIn, back)
            Area.Appearance -> AppearanceScreen(catalog, back)
            Area.Reader -> ReaderSettingsScreen(catalog, back)
            Area.Downloads -> DownloadsScreen(catalog, back)
            Area.Logins -> LoginsScreen(catalog.people, back)
            Area.Audible -> AudibleScreen(catalog, { topic = Area.Titles }, { topic = Area.Folders }, back)
            Area.Titles -> TitlesScreen(catalog, back)
            Area.Folders -> AudioFoldersScreen(catalog.audioFolders, back)
            Area.Users -> UsersScreen(catalog, back)
        }
    }
}

@Composable
private fun AllSettings(
    catalog: Catalog,
    onTopic: (Area) -> Unit,
    onSignIn: () -> Unit,
    onBack: () -> Unit,
) {
    val account by catalog.account.collectAsState()
    val snackbar = remember { SnackbarHostState() }
    val scope = rememberCoroutineScope()
    var changes by remember { mutableStateOf(false) }
    var leaves by remember { mutableStateOf(false) }
    val changed = stringResource(R.string.password_changed)
    val context = LocalContext.current
    val version =
        remember {
            context.packageManager
                .getPackageInfo(context.packageName, 0)
                .versionName
                .orEmpty()
        }

    val server by catalog.serverVersion.collectAsState()
    val load: suspend () -> String? = {
        catalog.checkServer()
        null
    }

    SettingsPage(stringResource(R.string.settings), snackbar, onBack, load) {
        if (account?.signedIn == false) item { Notice(null, account, onSignIn) }
        item {
            Block {
                Heading(account?.name.orEmpty())
                Muted(account?.address.orEmpty(), Modifier.padding(bottom = 8.dp))
                Way(stringResource(R.string.change_password), onClick = { changes = true })
                Way(stringResource(R.string.logins), onClick = { onTopic(Area.Logins) })
                Way(stringResource(R.string.sign_out), color = MaterialTheme.colorScheme.error, onClick = { leaves = true })
            }
        }
        item {
            Block {
                Heading(stringResource(R.string.app))
                Way(stringResource(R.string.appearance), stringResource(R.string.appearance_hint)) { onTopic(Area.Appearance) }
                Way(stringResource(R.string.reader), stringResource(R.string.reader_hint)) { onTopic(Area.Reader) }
                Way(stringResource(R.string.downloads), stringResource(R.string.downloads_hint)) { onTopic(Area.Downloads) }
                ReminderSetting(catalog, snackbar)
            }
        }
        item {
            Block {
                Heading(stringResource(R.string.library))
                Way(stringResource(R.string.audible), stringResource(R.string.audible_hint)) { onTopic(Area.Audible) }
                if (account?.isAdmin == true) {
                    Way(stringResource(R.string.audio_folders), stringResource(R.string.audio_folders_hint)) { onTopic(Area.Folders) }
                    Way(stringResource(R.string.users), stringResource(R.string.users_hint)) { onTopic(Area.Users) }
                }
            }
        }
        item { Versions(version, server) }
    }
    if (changes) {
        PasswordForm(
            title = stringResource(R.string.change_password),
            hint = null,
            asksCurrent = true,
            onSave = { current, password ->
                catalog.people.changePassword(current, password).also { if (it == null) scope.launch { snackbar.showSnackbar(changed) } }
            },
            onDismiss = { changes = false },
        )
    }
    if (leaves) {
        Confirm(
            Fact(stringResource(R.string.sign_out), stringResource(R.string.sign_out_hint)),
            stringResource(R.string.sign_out),
            onConfirm = { scope.launch { catalog.signOut() } },
            onDismiss = { leaves = false },
        )
    }
}

@Composable
private fun Versions(
    app: String,
    server: String?,
) = Block {
    Heading(stringResource(R.string.versions))
    VersionLine(stringResource(R.string.app), app)
    VersionLine(stringResource(R.string.server), server ?: stringResource(R.string.unknown))
    server?.let { versionProblem(app, it) }?.let { problem ->
        Row(Modifier.padding(vertical = 8.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
            Icon(painterResource(R.drawable.ic_warning), null, Modifier.size(20.dp), MaterialTheme.colorScheme.error)
            Text(problem, style = MaterialTheme.typography.bodySmall)
        }
    }
}

@Composable
private fun VersionLine(
    name: String,
    version: String,
) = Row(Modifier.fillMaxWidth().padding(vertical = 8.dp).semantics(mergeDescendants = true) {}, Arrangement.SpaceBetween) {
    Text(name)
    Text(version, color = MaterialTheme.colorScheme.onSurfaceVariant)
}

@Composable
private fun LoginsScreen(
    people: People,
    onBack: () -> Unit,
) {
    val snackbar = remember { SnackbarHostState() }
    val change = rememberTelling(snackbar)
    val logins by people.logins.collectAsState()

    SettingsPage(stringResource(R.string.logins), snackbar, onBack, load = people::loadLogins, loaded = logins != null) {
        items(logins.orEmpty(), { it.id }) { login -> Device(login) { change { people.signOut(login) } } }
    }
}

@Composable
private fun Device(
    login: Login,
    onSignOut: () -> Unit,
) = Block {
    Row(verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f).padding(vertical = 4.dp)) {
            Text(login.device, overflow = TextOverflow.Ellipsis, maxLines = 1)
            val seen = DateUtils.getRelativeTimeSpanString(login.lastSeen).toString()
            Muted(if (login.current) stringResource(R.string.this_device) else stringResource(R.string.last_active, seen))
        }
        if (!login.current) TextButton(onSignOut) { Text(stringResource(R.string.sign_out)) }
    }
}

@Composable
private fun UsersScreen(
    catalog: Catalog,
    onBack: () -> Unit,
) {
    val people = catalog.people
    val snackbar = remember { SnackbarHostState() }
    val change = rememberTelling(snackbar)
    val account by catalog.account.collectAsState()
    val members by people.members.collectAsState()
    var adds by remember { mutableStateOf(false) }
    var renews by remember { mutableStateOf<Member?>(null) }
    var deletes by remember { mutableStateOf<Member?>(null) }

    SettingsPage(
        stringResource(R.string.users),
        snackbar,
        onBack,
        load = people::loadMembers,
        loaded = members != null,
        actions = {
            IconButton({ adds = true }) { Icon(painterResource(R.drawable.ic_add), stringResource(R.string.add_user)) }
        },
    ) {
        item { Muted(stringResource(R.string.roles_hint), Modifier.widthIn(max = 560.dp).fillMaxWidth()) }
        items(members.orEmpty(), { it.id }) { member ->
            val own = member.id == account?.user
            Block {
                Heading(member.name)
                Muted(if (own) member.facts + " · " + stringResource(R.string.you) else member.facts)
                if (!own) {
                    Setting(stringResource(R.string.admin), null, member.isAdmin) { change { people.setAdmin(member, it) } }
                    Setting(stringResource(R.string.can_sign_in), null, !member.disabled) { change { people.setDisabled(member, !it) } }
                    Row(Modifier.fillMaxWidth(), Arrangement.End) {
                        TextButton({ renews = member }) { Text(stringResource(R.string.set_password)) }
                        TextButton({ deletes = member }) {
                            Text(stringResource(R.string.delete), color = MaterialTheme.colorScheme.error)
                        }
                    }
                }
            }
        }
    }
    if (adds) UserForm(people) { adds = false }
    renews?.let { member ->
        PasswordForm(
            title = stringResource(R.string.set_password),
            hint = stringResource(R.string.set_password_hint, member.name),
            asksCurrent = false,
            onSave = { _, password -> people.setPassword(member, password) },
            onDismiss = { renews = null },
        )
    }
    deletes?.let { member ->
        Confirm(member.deletion, stringResource(R.string.delete), { change { people.delete(member) } }) { deletes = null }
    }
}

@Composable
private fun UserForm(
    people: People,
    onDismiss: () -> Unit,
) {
    val name = rememberTextFieldState()
    val password = rememberTextFieldState()
    val repeated = rememberTextFieldState()
    var isAdmin by remember { mutableStateOf(false) }
    Form(
        title = stringResource(R.string.add_user),
        ready = name.text.isNotBlank() && password.text.isNotEmpty(),
        onSave = {
            passwordProblem(password.text.toString(), repeated.text.toString())
                ?: people.add(name.text.toString(), password.text.toString(), isAdmin)
        },
        onDismiss = onDismiss,
    ) {
        OutlinedTextField(
            name,
            Modifier.fillMaxWidth(),
            label = { Text(stringResource(R.string.name)) },
            keyboardOptions = KeyboardOptions(autoCorrectEnabled = false),
            lineLimits = TextFieldLineLimits.SingleLine,
        )
        PasswordField(password, R.string.password, ContentType.NewPassword)
        PasswordField(repeated, R.string.repeat_password, ContentType.NewPassword)
        Setting(stringResource(R.string.admin), null, isAdmin) { isAdmin = it }
    }
}

@Composable
private fun PasswordForm(
    title: String,
    hint: String?,
    asksCurrent: Boolean,
    onSave: suspend (String, String) -> String?,
    onDismiss: () -> Unit,
) {
    val current = rememberTextFieldState()
    val password = rememberTextFieldState()
    val repeated = rememberTextFieldState()
    Form(
        title = title,
        ready = password.text.isNotEmpty() && repeated.text.isNotEmpty() && (!asksCurrent || current.text.isNotEmpty()),
        onSave = {
            val new = password.text.toString()
            passwordProblem(new, repeated.text.toString()) ?: onSave(current.text.toString(), new)
        },
        onDismiss = onDismiss,
    ) {
        if (hint != null) Text(hint)
        if (asksCurrent) PasswordField(current, R.string.current_password, ContentType.Password)
        PasswordField(password, R.string.new_password, ContentType.NewPassword)
        PasswordField(repeated, R.string.repeat_password, ContentType.NewPassword)
    }
}

@Composable
private fun PasswordField(
    state: TextFieldState,
    label: Int,
    type: ContentType,
) = OutlinedSecureTextField(
    state,
    Modifier.fillMaxWidth().contentType(type),
    label = { Text(stringResource(label)) },
    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password),
)

@Composable
private fun Form(
    title: String,
    ready: Boolean,
    onSave: suspend () -> String?,
    onDismiss: () -> Unit,
    fields: @Composable ColumnScope.() -> Unit,
) {
    val scope = rememberCoroutineScope()
    var saving by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf<String?>(null) }
    AlertDialog(
        onDismissRequest = onDismiss,
        confirmButton = {
            TextButton({
                saving = true
                scope.launch {
                    problem = onSave()
                    saving = false
                    if (problem == null) onDismiss()
                }
            }, enabled = ready && !saving) { Text(stringResource(R.string.save)) }
        },
        dismissButton = { TextButton(onDismiss) { Text(stringResource(R.string.cancel)) } },
        title = { Text(title) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), Arrangement.spacedBy(8.dp)) {
                fields()
                problem?.let { Text(it, color = MaterialTheme.colorScheme.error) }
            }
        },
    )
}

@Composable
fun rememberTelling(snackbar: SnackbarHostState): (suspend () -> String?) -> Unit {
    val scope = rememberCoroutineScope()
    return { change -> scope.launch { change()?.let { snackbar.showSnackbar(it) } } }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SettingsPage(
    title: String,
    snackbar: SnackbarHostState,
    onBack: () -> Unit,
    load: suspend () -> String? = { null },
    loaded: Boolean = true,
    actions: @Composable RowScope.() -> Unit = {},
    bar: @Composable () -> Unit = { Text(title) },
    content: LazyListScope.() -> Unit,
) {
    val scope = rememberCoroutineScope()
    val background = MaterialTheme.colorScheme.background
    var problem by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(Unit) { problem = load() }

    Scaffold(
        topBar = {
            TopAppBar(
                title = bar,
                navigationIcon = {
                    IconButton(onBack) { Icon(painterResource(R.drawable.ic_back), stringResource(R.string.go_back)) }
                },
                actions = actions,
                colors = TopAppBarDefaults.topAppBarColors(containerColor = background, scrolledContainerColor = background),
            )
        },
        snackbarHost = { SnackbarHost(snackbar) },
    ) { padding ->
        LazyColumn(
            Modifier.padding(top = padding.calculateTopPadding()).imePadding().fillMaxSize(),
            contentPadding = PaddingValues(16.dp, 0.dp, 16.dp, 16.dp + padding.calculateBottomPadding()),
            verticalArrangement = Arrangement.spacedBy(14.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            problem?.let { text ->
                item {
                    Block {
                        Text(text)
                        TextButton({ scope.launch { problem = load() } }) { Text(stringResource(R.string.try_again)) }
                    }
                }
            }
            if (loaded) {
                content()
            } else if (problem == null) {
                item { Loading() }
            }
        }
    }
}

@Composable
fun Block(content: @Composable ColumnScope.() -> Unit) =
    Surface(Modifier.widthIn(max = 560.dp).fillMaxWidth(), RoundedCornerShape(16.dp), MaterialTheme.colorScheme.surface) {
        Column(Modifier.padding(16.dp, 12.dp), content = content)
    }

@Composable
fun Heading(text: String) =
    Text(
        text,
        Modifier.semantics { heading() },
        fontWeight = FontWeight.SemiBold,
        overflow = TextOverflow.Ellipsis,
        maxLines = 2,
        style = MaterialTheme.typography.titleMedium,
    )

@Composable
fun Way(
    name: String,
    hint: String? = null,
    color: Color = MaterialTheme.colorScheme.onSurface,
    onClick: () -> Unit,
) {
    Row(
        Modifier.fillMaxWidth().clickable(onClick = onClick).padding(vertical = 12.dp),
        Arrangement.spacedBy(16.dp),
        Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Text(name, color = color)
            if (hint != null) Muted(hint)
        }
        Icon(painterResource(R.drawable.ic_next), null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

@Composable
fun Choice(
    name: String,
    on: Boolean,
    onChoose: () -> Unit,
) {
    Row(
        Modifier.fillMaxWidth().selectable(on, role = Role.RadioButton, onClick = onChoose).padding(vertical = 8.dp),
        Arrangement.spacedBy(12.dp),
        Alignment.CenterVertically,
    ) {
        RadioButton(on, null)
        Text(name)
    }
}

@Composable
fun Confirm(
    question: Fact,
    answer: String,
    onConfirm: () -> Unit,
    onDismiss: () -> Unit,
) = AlertDialog(
    onDismissRequest = onDismiss,
    confirmButton = {
        TextButton({
            onDismiss()
            onConfirm()
        }) { Text(answer, color = MaterialTheme.colorScheme.error) }
    },
    dismissButton = { TextButton(onDismiss) { Text(stringResource(R.string.cancel)) } },
    title = { Text(question.name) },
    text = { Text(question.value) },
)

@Composable
fun Doing(
    errand: Errand,
    onStop: () -> Unit = errand::stop,
) {
    val stage by errand.stage.collectAsState()
    val outcome by errand.outcome.collectAsState()
    val now = stage
    if (now == null) {
        outcome?.let { Muted(it, Modifier.padding(vertical = 8.dp)) }
        return
    }
    Row(Modifier.fillMaxWidth().padding(vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f), Arrangement.spacedBy(6.dp)) {
            Text(now.title, overflow = TextOverflow.Ellipsis, maxLines = 1)
            now.part?.let { LinearProgressIndicator({ it }, Modifier.fillMaxWidth()) } ?: LinearProgressIndicator(Modifier.fillMaxWidth())
            if (now.detail.isNotEmpty()) Muted(now.detail)
        }
        TextButton(onStop, enabled = !now.isStopping) { Text(stringResource(R.string.cancel)) }
    }
}
