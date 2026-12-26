package app.shelfmark.android

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.shelfmark.library.Catalog
import app.shelfmark.library.Kind
import app.shelfmark.library.Pick
import app.shelfmark.library.Problem

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ShelfScreen(
    catalog: Catalog,
    pick: Pick,
    onChoose: (Long) -> Unit,
    onSignIn: () -> Unit,
    onBack: () -> Unit,
    bar: @Composable () -> Unit,
) {
    val books by remember(pick) { catalog.books(pick) }.collectAsState(null)
    val downloads by catalog.downloads.collectAsState()
    val asList by catalog.isList.collectAsState()
    val account by catalog.account.collectAsState()
    var problem by remember { mutableStateOf<Problem?>(null) }
    val background = MaterialTheme.colorScheme.background

    LaunchedEffect(pick) { problem = catalog.load(pick) }

    Scaffold(
        topBar = {
            TopAppBar(
                title = {
                    Column {
                        Text(pick.name, overflow = TextOverflow.Ellipsis, maxLines = 1)
                        books?.let { Muted(pluralStringResource(R.plurals.books, it.size, it.size)) }
                    }
                },
                navigationIcon = {
                    IconButton(onBack) { Icon(painterResource(R.drawable.ic_back), stringResource(R.string.go_back)) }
                },
                actions = { LayoutButton(catalog, asList) },
                colors = TopAppBarDefaults.topAppBarColors(containerColor = background, scrolledContainerColor = background),
            )
        },
        bottomBar = bar,
    ) { padding ->
        LazyVerticalGrid(
            COVERS,
            Modifier.padding(top = padding.calculateTopPadding()).fillMaxSize(),
            contentPadding = PaddingValues(MARGIN, 8.dp, MARGIN, 16.dp + padding.calculateBottomPadding()),
            verticalArrangement = Arrangement.spacedBy(if (asList) 14.dp else 20.dp),
            horizontalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            if (problem != null) wide { Notice(problem, account, onSignIn) }
            books(books.orEmpty(), downloads, asList, numbered = pick.kind == Kind.Series, onChoose)
            if (books == null && problem == null) wide { Loading() }
            if (books?.isEmpty() == true) wide { Remark(stringResource(R.string.no_matches)) }
        }
    }
}
