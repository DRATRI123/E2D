package app.businessos.ui

import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.statusBarsPadding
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
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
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
import kotlinx.coroutines.launch
import uniffi.bos_core.DocType
import uniffi.bos_core.LinkState
import uniffi.bos_core.Side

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
                Column {
                    ErrorBox(failed)
                    SecondButton(stringResource(R.string.try_again)) { attempt++ }
                }
            }
            !open -> Box(Modifier.fillMaxSize(), Alignment.Center) { CircularProgressIndicator() }
            app.hasPin && !app.unlocked -> LockScreen()
            !app.demo && app.team.info?.state == LinkState.LOADING -> FirstLoad()
            !app.hasBusiness -> Onboarding()
            else -> Column {
                if (app.demo) DemoBanner()
                // Closing the sample business starts the screens of the real one afresh.
                key(app.demo) {
                    val top = if (app.demo) WindowInsets.statusBars else WindowInsets(0)
                    Box(Modifier.consumeWindowInsets(top)) { Main() }
                }
            }
        }
    }
}

/** Sample data must never be taken for real data. */
@Composable
private fun DemoBanner() {
    val app = LocalApp.current
    val action = rememberAction()
    Surface(color = MaterialTheme.colorScheme.tertiaryContainer) {
        Row(Modifier.fillMaxWidth().statusBarsPadding().padding(start = 16.dp), Arrangement.SpaceBetween, Alignment.CenterVertically) {
            Text(stringResource(R.string.demo_banner), Modifier.weight(1f), style = MaterialTheme.typography.labelLarge)
            TextButton({ action.run { app.closeDemo() } }) { Text(stringResource(R.string.close_demo)) }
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
internal fun Main(nav: NavHostController = rememberNavController()) {
    val app = LocalApp.current
    val scope = rememberCoroutineScope()
    val route = nav.currentBackStackEntryAsState().value?.destination?.route
    var listed by rememberSaveable { mutableStateOf(DocType.TAX_INVOICE) }
    val onTab = Tab.entries.any { it.route == route }
    Scaffold(
        // Each screen has its own top bar and handles the system bars itself.
        contentWindowInsets = WindowInsets(0),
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
            // On the list of quotations it makes a quotation, and so on. Everywhere else a bill.
            val type = if (route == Tab.Bills.route) listed else DocType.TAX_INVOICE
            val label = if (type == DocType.TAX_INVOICE) stringResource(R.string.new_bill) else type.label()
            if (onTab && route != "more" && app.team.may("sell")) ExtendedFloatingActionButton(
                // The library hides the text from screen readers, so the name is given here.
                modifier = Modifier.semantics { contentDescription = label },
                onClick = {
                    scope.launch {
                        // A half-made quotation is held, so that the button always makes what it says.
                        if (app.cart.head.docType != type) app.cart.start(type)
                        nav.navigate("newbill")
                    }
                },
                icon = { Icon(Icons.Filled.Add, null) },
                text = { Text(label) },
                containerColor = MaterialTheme.colorScheme.primary,
                contentColor = MaterialTheme.colorScheme.onPrimary,
            )
        },
    ) { pad -> Routes(nav, pad) { listed = it } }
}

@Composable
private fun Routes(nav: NavHostController, pad: PaddingValues, onList: (DocType) -> Unit) {
    val back: () -> Unit = { nav.popBackStack() }
    NavHost(nav, "home", Modifier.padding(bottom = pad.calculateBottomPadding())) {
        val open: (String) -> Unit = { if (Tab.entries.any { t -> t.route == it }) nav.tab(it) else nav.navigate(it) }
        composable("home") { HomeScreen(open) }
        composable("bills") { BillsScreen(onList, nav::navigate) }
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
        composable("pdf/{id}") {
            val id = it.arg("id")
            PdfScreen(stringResource(R.string.see_bill), back, id) { context -> billFile(context, id) }
        }
        composable("note/{id}") { NoteScreen(it.arg("id"), back, nav::navigate) }
        composable("drafts") { DraftsScreen(back, nav::navigate) }
        composable("payments") { PaymentsScreen(back, nav::navigate) }
        composable("payment/{id}") { PaymentScreen(it.arg("id"), back, nav::navigate) }
        composable("receive/{side}/{id}") { ReceiveScreen(Side.valueOf(it.arg("side")), it.arg("id"), back) }
        composable("purchases") { PurchasesScreen(back, nav::navigate) }
        composable("newpurchase") {
            NewPurchaseScreen(back) { id -> nav.navigate("bill/$id?new=0") { popUpTo("newpurchase") { inclusive = true } } }
        }
        composable("expenses") { ExpensesScreen(back, nav::navigate) }
        composable("expense") { ExpenseForm(back) }
        composable("reports") { ReportsScreen(back, nav::navigate) }
        composable("report/{key}/{period}") { ReportScreen(it.arg("key"), it.arg("period"), null, back, nav::navigate) }
        composable("statement/{key}/{id}") { ReportScreen(it.arg("key"), "year", it.arg("id"), back, nav::navigate) }
        composable("downloads") { DownloadsScreen(back) }
        composable("import") { ImportScreen(back, nav::navigate) }
        composable("backup") { BackupScreen(back, nav::navigate) }
        composable("restore") { RestoreScreen(back) { nav.tab("home") } }
        composable("bank") { BankScreen(back) }
        composable("terms") { TermsScreen(back) }
        composable("design") { DesignScreen(back, nav::navigate) }
        composable("branches") { BranchesScreen(back, nav::navigate) }
        composable("addbranch") { AddBranchScreen(back) }
        composable("product/{id}") { ProductForm(it.arg("id"), nav::navigate, back) }
        composable("stock") { StockScreen(back, nav::navigate) }
        composable("expiring") { ExpiringScreen(back) }
        composable("batches/{id}") { BatchesScreen(it.arg("id"), back) }
        composable("changestock/{id}") { ChangeStockScreen(it.arg("id"), back) }
        composable("rooms") { RoomsScreen(back) }
        composable("transfers") { TransfersScreen(back, nav::navigate) }
        composable("newtransfer") { NewTransferScreen(back) }
        composable("counts") { CountsScreen(back, nav::navigate) }
        composable("count/{id}") { CountScreen(it.arg("id"), back) }
        composable("prices") { PricesScreen(back, nav::navigate) }
        composable("pricelist/{id}") { PriceListScreen(it.arg("id"), back) }
        composable("schemes") { SchemesScreen(back) }
        composable("coupons") { CouponsScreen(back) }
        composable("labels") { LabelsScreen(back, nav::navigate) }
        composable("scale") { ScaleScreen(back) }
        composable("counter") { CounterScreen(back, nav::navigate) }
        composable("books") { BooksScreen(back, nav::navigate) }
        composable("accounts") { AccountsScreen(back) }
        composable("vouchers") { VouchersScreen(back, nav::navigate) }
        composable("newvoucher") { NewVoucherScreen(back) }
        composable("years") { YearsScreen(back) }
        composable("reconcile") { BankMatchScreen(back) }
        composable("cheques") { ChequesScreen(back, nav::navigate) }
        composable("gst") { GstScreen(back, nav::navigate) }
        composable("gst/{from}/{to}") { GstPeriodScreen(it.arg("from"), it.arg("to"), back, nav::navigate) }
        composable("papers/{id}") { GstPapersScreen(it.arg("id"), back, nav::navigate) }
        composable("medicines") { MedicineHomeScreen(back, nav::navigate) }
        composable("claims") { ClaimsScreen(back) }
        composable("medicine/{id}") { MedicineScreen(it.arg("id"), back, nav::navigate) }
        composable("shifts") { ShiftsScreen(back) }
        composable("party/{id}") { PartyScreen(it.arg("id"), back, nav::navigate) }
        composable("partyform/{id}") { PartyForm(it.arg("id"), back) }
        composable("company") { CompanyScreen(back) }
        composable("lock") { LockSettings(back) }
        composable("printer") { PrinterScreen(back) }
        composable("check") { CheckScreen(back) }
        composable("server") { ServerScreen(back, nav::navigate) }
        composable("serverbackups") { ServerBackupsScreen(back) }
        composable("refused") { RefusedScreen(back) }
        composable("questions") { QuestionsScreen(back, nav::navigate) }
        composable("held") { HeldScreen(back) }
        composable("staff") { StaffScreen(back, nav::navigate) }
        composable("person/{id}") { PersonScreen(it.arg("id"), back) }
        composable("roles") { RolesScreen(back, nav::navigate) }
        composable("role/{id}") { RoleScreen(it.arg("id"), back) }
        composable("devices") { DevicesScreen(back) }
        composable("approvals") { ApprovalsScreen(back) }
        composable("attendance") { AttendanceScreen(back) }
        composable("tasks") { TasksScreen(back) }
        composable("targets") { TargetsScreen(back) }
        composable("activity") { ActivityScreen(back) }
        composable("about") { AboutScreen(back) }
    }
}

private fun androidx.navigation.NavBackStackEntry.arg(name: String): String = arguments?.getString(name).orEmpty()
