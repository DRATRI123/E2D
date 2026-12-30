package app.businessos.ui

import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Home
import androidx.compose.material.icons.filled.Menu
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExtendedFloatingActionButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.navigation.NavHostController
import androidx.navigation.compose.NavHost
import androidx.navigation.compose.composable
import androidx.navigation.compose.currentBackStackEntryAsState
import androidx.navigation.compose.rememberNavController
import app.businessos.R

@Composable
fun BusinessApp() {
    val app = LocalApp.current
    var error by remember { mutableStateOf<Throwable?>(null) }
    var attempt by remember { mutableIntStateOf(0) }
    var open by remember { mutableStateOf(false) }
    LaunchedEffect(attempt) {
        error = null
        try {
            app.open()
            open = true
        } catch (e: Exception) {
            error = e
        }
    }
    Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
        val failed = error
        when {
            failed != null -> Box(Modifier.safeDrawingPadding().padding(24.dp), Alignment.Center) {
                androidx.compose.foundation.layout.Column {
                    ErrorBox(failed)
                    SecondButton(stringResource(R.string.try_again)) { attempt++ }
                }
            }
            !open -> Box(Modifier.fillMaxSize(), Alignment.Center) { CircularProgressIndicator() }
            app.hasPin && !app.unlocked -> LockScreen()
            !app.hasBusiness -> Onboarding()
            else -> Main()
        }
    }
}

private enum class Tab(val route: String, @StringRes val label: Int) {
    Home("home", R.string.tab_home),
    Bills("bills", R.string.tab_bills),
    Products("products", R.string.tab_products),
    Parties("parties", R.string.tab_parties),
    More("more", R.string.tab_more),
}

@Composable
private fun TabIcon(tab: Tab) = when (tab) {
    Tab.Home -> Icon(Icons.Filled.Home, null)
    Tab.Bills -> Icon(painterResource(R.drawable.ic_bill), null)
    Tab.Products -> Icon(painterResource(R.drawable.ic_box), null)
    Tab.Parties -> Icon(painterResource(R.drawable.ic_people), null)
    Tab.More -> Icon(Icons.Filled.Menu, null)
}

private fun NavHostController.tab(route: String) = navigate(route) {
    popUpTo("home") { saveState = true }
    launchSingleTop = true
    restoreState = true
}

@Composable
private fun Main() {
    val nav = rememberNavController()
    val route = nav.currentBackStackEntryAsState().value?.destination?.route
    val onTab = Tab.entries.any { it.route == route }
    Scaffold(
        // Each screen has its own top bar and handles the system bars itself.
        contentWindowInsets = androidx.compose.foundation.layout.WindowInsets(0),
        bottomBar = {
            if (onTab) NavigationBar(containerColor = MaterialTheme.colorScheme.surfaceContainer) {
                for (t in Tab.entries) NavigationBarItem(
                    selected = route == t.route,
                    onClick = { nav.tab(t.route) },
                    icon = { TabIcon(t) },
                    label = { Text(stringResource(t.label), maxLines = 1, overflow = TextOverflow.Ellipsis) },
                )
            }
        },
        floatingActionButton = {
            val newBill = stringResource(R.string.new_bill)
            if (onTab && route != "more") ExtendedFloatingActionButton(
                // The library hides the text from screen readers, so the name is given here.
                modifier = Modifier.semantics { contentDescription = newBill },
                onClick = { nav.navigate("newbill") },
                icon = { Icon(Icons.Filled.Add, null) },
                text = { Text(newBill) },
                containerColor = MaterialTheme.colorScheme.primary,
                contentColor = MaterialTheme.colorScheme.onPrimary,
            )
        },
    ) { pad -> Routes(nav, pad) }
}

@Composable
private fun Routes(nav: NavHostController, pad: PaddingValues) {
    val back: () -> Unit = { nav.popBackStack() }
    NavHost(nav, "home", Modifier.padding(bottom = pad.calculateBottomPadding())) {
        composable("home") { HomeScreen(nav::navigate, nav::tab) }
        composable("bills") { BillsScreen(nav::navigate) }
        composable("products") { ProductsScreen(nav::navigate) }
        composable("parties") { PartiesScreen(nav::navigate) }
        composable("more") { MoreScreen(nav::navigate) }
        composable("newbill") {
            NewBillScreen(back) { id ->
                nav.navigate("bill/$id?new=1") { popUpTo("newbill") { inclusive = true } }
            }
        }
        composable("bill/{id}?new={new}") {
            BillScreen(it.arg("id"), it.arg("new") == "1", back, nav::navigate)
        }
        composable("pdf/{id}") { PdfScreen(it.arg("id"), back) }
        composable("product/{id}") { ProductForm(it.arg("id"), back) }
        composable("party/{id}") { PartyScreen(it.arg("id"), back, nav::navigate) }
        composable("partyform/{id}") { PartyForm(it.arg("id"), back) }
        composable("company") { CompanyScreen(back) }
        composable("lock") { LockSettings(back) }
        composable("printer") { PrinterScreen(back) }
        composable("check") { CheckScreen(back) }
        composable("about") { AboutScreen(back) }
    }
}

private fun androidx.navigation.NavBackStackEntry.arg(name: String): String = arguments?.getString(name).orEmpty()
