package app.shelfmark.android

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedSecureTextField
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.autofill.ContentType
import androidx.compose.ui.autofill.contentType
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.colorResource
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import app.shelfmark.library.Account
import app.shelfmark.library.Catalog
import app.shelfmark.library.Problem
import kotlinx.coroutines.launch

@Composable
fun SignInScreen(
    catalog: Catalog,
    account: Account?,
    onDone: () -> Unit,
) {
    val scope = rememberCoroutineScope()
    val address = rememberTextFieldState(account?.address.orEmpty())
    val name = rememberTextFieldState(account?.name.orEmpty())
    val password = rememberTextFieldState()
    var working by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf<Problem?>(null) }
    val ready = !working && address.text.isNotBlank() && name.text.isNotBlank() && password.text.isNotEmpty()
    val exposed = address.text.trim().startsWith("http://")
    val signIn = {
        if (ready) {
            working = true
            scope.launch {
                problem = catalog.signIn(address.text.toString(), name.text.toString(), password.text.toString())
                working = false
                if (problem == null) onDone()
            }
        }
    }

    val field = Modifier.widthIn(max = 480.dp).fillMaxWidth()
    Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
        Column(
            Modifier
                .systemBarsPadding()
                .imePadding()
                .verticalScroll(rememberScrollState())
                .padding(24.dp),
            Arrangement.spacedBy(16.dp, Alignment.CenterVertically),
            Alignment.CenterHorizontally,
        ) {
            Image(
                painterResource(R.drawable.ic_launcher_foreground),
                null,
                Modifier.size(88.dp).clip(RoundedCornerShape(20.dp)).background(colorResource(R.color.icon_background)),
            )
            Text(stringResource(R.string.app_name), style = MaterialTheme.typography.headlineMedium)
            Text(
                stringResource(R.string.sign_in_hint),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                textAlign = TextAlign.Center,
            )
            OutlinedTextField(
                address,
                field,
                label = { Text(stringResource(R.string.address)) },
                placeholder = { Text(stringResource(R.string.address_example)) },
                supportingText = if (exposed) ({ Text(stringResource(R.string.not_encrypted)) }) else null,
                keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, keyboardType = KeyboardType.Uri, imeAction = ImeAction.Next),
                lineLimits = TextFieldLineLimits.SingleLine,
            )
            OutlinedTextField(
                name,
                field.contentType(ContentType.Username),
                label = { Text(stringResource(R.string.name)) },
                keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, imeAction = ImeAction.Next),
                lineLimits = TextFieldLineLimits.SingleLine,
            )
            OutlinedSecureTextField(
                password,
                field.contentType(ContentType.Password),
                label = { Text(stringResource(R.string.password)) },
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password, imeAction = ImeAction.Go),
                onKeyboardAction = { signIn() },
            )
            problem?.let {
                Text(stringResource(it.label), color = MaterialTheme.colorScheme.error, textAlign = TextAlign.Center)
            }
            Button(signIn, field, enabled = ready) {
                if (working) {
                    CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp)
                } else {
                    Text(stringResource(R.string.sign_in))
                }
            }
        }
    }
}

private val Problem.label
    get() =
        when (this) {
            Problem.Unreachable -> R.string.unreachable
            Problem.NotShelfmark -> R.string.not_shelfmark
            Problem.Proxy -> R.string.proxy
            Problem.NotSetUp -> R.string.not_set_up
            Problem.WrongLogin -> R.string.wrong_login
            Problem.TooManyTries -> R.string.too_many_tries
            Problem.Outdated -> R.string.outdated
            Problem.SignedOut -> R.string.signed_out
            Problem.Failed -> R.string.failed
        }
