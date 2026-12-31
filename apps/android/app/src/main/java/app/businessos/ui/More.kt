package app.businessos.ui

import android.Manifest
import android.annotation.SuppressLint
import android.bluetooth.BluetoothDevice
import android.content.pm.PackageManager
import android.os.Build
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import app.businessos.BuildConfig
import app.businessos.R
import app.businessos.device.pairedDevices
import app.businessos.device.printTest
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

@Composable
private fun Setting(title: String, content: @Composable ColumnScope.() -> Unit) =
    Column(Modifier.padding(horizontal = 16.dp, vertical = 4.dp)) {
        Section(title)
        content()
    }

@Composable
fun MoreScreen(open: (String) -> Unit) {
    val app = LocalApp.current
    val scope = rememberCoroutineScope()
    val action = rememberAction()
    fun may(vararg rights: String) = app.team.may(*rights)
    Screen(stringResource(R.string.tab_more), null) { pad ->
        Column(Modifier.padding(pad).fillMaxSize().verticalScroll(rememberScrollState())) {
            Setting(stringResource(R.string.money)) {}
            if (may("buy")) MenuRow(stringResource(R.string.purchases), stringResource(R.string.purchases_help)) { open("purchases") }
            if (may("cash_shift", "sell")) MenuRow(stringResource(R.string.counter), stringResource(R.string.counter_help)) { open("counter") }
            if (may("adjust_stock", "move_stock", "count_stock")) MenuRow(stringResource(R.string.stock), stringResource(R.string.stock_help)) { open("stock") }
            if (may("edit_prices")) MenuRow(stringResource(R.string.prices_and_offers), stringResource(R.string.prices_and_offers_help)) { open("prices") }
            if (may("receive_money", "see_books")) MenuRow(stringResource(R.string.payments), stringResource(R.string.payments_help)) { open("payments") }
            if (may("expenses", "see_books")) MenuRow(stringResource(R.string.expenses)) { open("expenses") }
            if (may("see_reports", "sell", "see_books")) MenuRow(stringResource(R.string.reports)) { open("reports") }
            if (may("see_books")) MenuRow(stringResource(R.string.books), stringResource(R.string.books_help)) { open("books") }
            if (may("gst")) MenuRow(stringResource(R.string.gst_returns), stringResource(R.string.gst_returns_help)) { open("gst") }
            if (may("sell", "edit_products")) MenuRow(stringResource(R.string.medicines), stringResource(R.string.medicines_help)) { open("medicines") }
            if (may("sell")) MenuRow(stringResource(R.string.held_bills)) { open("drafts") }
            Setting(stringResource(R.string.team)) {}
            if (!app.demo) MenuRow(stringResource(R.string.server), stringResource(R.string.server_help)) { open("server") }
            if (may("staff")) MenuRow(stringResource(R.string.staff), stringResource(R.string.staff_help)) { open("staff") }
            MenuRow(stringResource(R.string.approvals), stringResource(R.string.approvals_help)) { open("approvals") }
            MenuRow(stringResource(R.string.tasks)) { open("tasks") }
            MenuRow(stringResource(R.string.attendance)) { open("attendance") }
            MenuRow(stringResource(R.string.targets)) { open("targets") }
            if (may("see_activity")) MenuRow(stringResource(R.string.activity), stringResource(R.string.activity_help)) { open("activity") }
            Setting(stringResource(R.string.your_data)) {}
            if (!app.demo && may("settings")) MenuRow(stringResource(R.string.backup), stringResource(R.string.backup_help)) { open("backup") }
            if (may("edit_products", "edit_parties")) MenuRow(stringResource(R.string.import_title), stringResource(R.string.import_help)) { open("import") }
            MenuRow(stringResource(R.string.downloads), stringResource(R.string.downloads_help)) { open("downloads") }
            if (app.team.me?.seesEverything != false) MenuRow(stringResource(R.string.check_data), stringResource(R.string.check_data_help)) { open("check") }
            Setting(stringResource(R.string.settings)) {}
            if (may("settings")) MenuRow(stringResource(R.string.company_details)) { open("company") }
            if (may("settings")) MenuRow(stringResource(R.string.gst_places), stringResource(R.string.gst_places_help)) { open("branches") }
            if (may("settings")) MenuRow(stringResource(R.string.bill_design), stringResource(R.string.bill_design_help)) { open("design") }
            if (may("settings")) MenuRow(stringResource(R.string.bank_and_upi)) { open("bank") }
            if (may("settings")) MenuRow(stringResource(R.string.terms_and_due)) { open("terms") }
            MenuRow(stringResource(R.string.printer), stringResource(R.string.printer_help)) { open("printer") }
            MenuRow(stringResource(R.string.app_lock), stringResource(if (app.hasPin) R.string.on else R.string.off)) { open("lock") }
            Setting(stringResource(R.string.app_language)) { LanguageChips() }
            Setting(stringResource(R.string.colours)) {
                Chips(
                    listOf("system" to stringResource(R.string.like_phone), "light" to stringResource(R.string.light), "dark" to stringResource(R.string.dark)),
                    app.theme,
                ) { scope.launch { app.chooseTheme(it) } }
            }
            if (!app.demo) MenuRow(stringResource(R.string.open_demo), stringResource(R.string.open_demo_help)) { action.run { app.openDemo() } }
            if (action.busy) Waiting()
            ErrorBox(action.error)
            MenuRow(stringResource(R.string.about)) { open("about") }
        }
    }
}

@Composable
fun CheckScreen(onBack: () -> Unit) {
    val state by rememberLoad { read { checkData() } }
    FormScreen(stringResource(R.string.check_data), onBack) {
        Muted(stringResource(R.string.check_data_long))
        Loaded(state) { problems ->
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                if (problems.isEmpty()) {
                    StatusChip(stringResource(R.string.all_right), Tone.Good)
                    Text(stringResource(R.string.check_ok))
                } else {
                    StatusChip(stringResource(R.string.problems_found, problems.size), Tone.Bad)
                    for (p in problems) Text("${p.check}: ${p.record}")
                }
            }
        }
    }
}

@Composable
fun PrinterScreen(onBack: () -> Unit) {
    val context = LocalContext.current
    val action = rememberAction()
    fun allowed() = Build.VERSION.SDK_INT < Build.VERSION_CODES.S ||
        ContextCompat.checkSelfPermission(context, Manifest.permission.BLUETOOTH_CONNECT) == PackageManager.PERMISSION_GRANTED
    var granted by remember { mutableStateOf(allowed()) }
    var asked by remember { mutableStateOf(false) }
    var look by remember { mutableIntStateOf(0) }
    var sent by remember { mutableStateOf(false) }
    val app = LocalApp.current
    val state by rememberLoad { read { Triple(setting("printer").orEmpty(), setting("printer_name").orEmpty(), setting("printer_paper") ?: "80") } }
    val saved = (state as? Load.Ready)?.value
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {
        granted = it
        asked = true
    }
    FormScreen(stringResource(R.string.printer), onBack) {
        Text(stringResource(R.string.printer_steps))
        if (saved != null) {
            Section(stringResource(R.string.paper_width))
            Chips(listOf("58" to "58 mm", "80" to "80 mm"), saved.third) { action.run { app.write { setSetting("printer_paper", it) } } }
            if (saved.first.isNotEmpty()) {
                StatusChip(saved.second.ifEmpty { saved.first }, Tone.Good)
                SecondButton(stringResource(R.string.test_print), enabled = !action.busy) {
                    sent = false
                    action.run {
                        // The Hindi line stays Hindi in both app languages: it is what the test checks.
                        withContext(Dispatchers.IO) { printTest(context, saved.first, "BusinessOS TEST PRINT", "हिन्दी टेस्ट प्रिंट") }
                        sent = true
                    }
                }
            }
            Section(stringResource(R.string.choose_printer))
        }
        ErrorBox(action.error)
        if (action.busy) Waiting()
        if (sent) Text(stringResource(R.string.print_sent))
        if (!granted) {
            if (asked) Text(stringResource(R.string.bluetooth_denied))
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) SecondButton(stringResource(R.string.allow_bluetooth)) {
                ask.launch(Manifest.permission.BLUETOOTH_CONNECT)
            }
            return@FormScreen
        }
        val devices = remember(look) { pairedDevices(context) }
        when {
            devices == null -> Text(stringResource(R.string.bluetooth_off))
            devices.isEmpty() -> Text(stringResource(R.string.no_printers))
            else -> for (d in devices) PrinterRow(d, enabled = !action.busy) {
                sent = false
                action.run {
                    val name = printerName(d)
                    app.write {
                        setSetting("printer", d.address)
                        setSetting("printer_name", name)
                    }
                }
            }
        }
        SecondButton(stringResource(R.string.look_again)) { look++ }
    }
}

@android.annotation.SuppressLint("MissingPermission")
private fun printerName(d: BluetoothDevice): String = d.name ?: d.address

@Composable
private fun PrinterRow(d: BluetoothDevice, enabled: Boolean, onClick: () -> Unit) =
    Panel(onClick = if (enabled) onClick else null) {
        Column(Modifier.padding(16.dp)) {
            Text(printerName(d))
            Muted(stringResource(R.string.tap_to_choose))
        }
    }

@Composable
fun AboutScreen(onBack: () -> Unit) {
    val context = LocalContext.current
    val licences = remember { context.assets.open("licences.txt").bufferedReader().use { it.readText() } }
    FormScreen(stringResource(R.string.about), onBack) {
        Text(stringResource(R.string.version, BuildConfig.VERSION_NAME))
        Text(stringResource(R.string.about_text))
        Muted(stringResource(R.string.hindi_review))
        Section(stringResource(R.string.licences))
        // One Text per paragraph keeps a very long text quick to draw.
        for (part in remember(licences) { licences.split("\n\n") }) Muted(part)
    }
}
