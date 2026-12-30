package app.businessos.ui

import android.Manifest
import android.bluetooth.BluetoothDevice
import android.content.pm.PackageManager
import android.os.Build
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.CheckCircle
import androidx.compose.material.icons.filled.Edit
import androidx.compose.material.icons.filled.Info
import androidx.compose.material.icons.filled.Lock
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.res.vectorResource
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import app.businessos.BuildConfig
import app.businessos.R
import app.businessos.device.pairedDevices
import app.businessos.device.printTest
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Chips(options: List<Pair<String, Int>>, selected: String?, onPick: (String) -> Unit) {
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        for ((code, label) in options) FilterChip(selected == code, { onPick(code) }, { Text(stringResource(label)) })
    }
}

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
    val billLanguage by rememberLoad { read { setting("bill_language") } ?: "en" }
    Screen(stringResource(R.string.tab_more), null) { pad ->
        Column(Modifier.padding(pad).fillMaxSize().verticalScroll(rememberScrollState())) {
            MenuRow(stringResource(R.string.company_details), icon = Icons.Filled.Edit) { open("company") }
            MenuRow(
                stringResource(R.string.app_lock), stringResource(if (app.hasPin) R.string.on else R.string.off),
                Icons.Filled.Lock,
            ) { open("lock") }
            MenuRow(stringResource(R.string.test_print), stringResource(R.string.test_print_help), ImageVector.vectorResource(R.drawable.ic_bill)) { open("printer") }
            MenuRow(stringResource(R.string.check_data), stringResource(R.string.check_data_help), Icons.Filled.CheckCircle) { open("check") }
            MenuRow(stringResource(R.string.about), icon = Icons.Filled.Info) { open("about") }
            Setting(stringResource(R.string.app_language)) { LanguageChips() }
            Setting(stringResource(R.string.bill_language)) {
                Chips(
                    listOf("en" to R.string.english, "hi" to R.string.hindi, "both" to R.string.both),
                    (billLanguage as? Load.Ready)?.value,
                ) { scope.launch { app.write { setSetting("bill_language", it) } } }
            }
            Setting(stringResource(R.string.colours)) {
                Chips(listOf("system" to R.string.like_phone, "light" to R.string.light, "dark" to R.string.dark), app.theme) {
                    scope.launch { app.chooseTheme(it) }
                }
            }
            Muted(stringResource(R.string.no_backup_yet), Modifier.padding(16.dp))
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
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {
        granted = it
        asked = true
    }
    FormScreen(stringResource(R.string.test_print), onBack) {
        Text(stringResource(R.string.printer_steps))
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
                    // The Hindi line stays Hindi in both app languages: it is what the test checks.
                    withContext(Dispatchers.IO) { printTest(d, "BusinessOS TEST PRINT", "हिन्दी टेस्ट प्रिंट") }
                    sent = true
                }
            }
        }
        SecondButton(stringResource(R.string.look_again)) { look++ }
    }
}

@android.annotation.SuppressLint("MissingPermission")
@Composable
private fun PrinterRow(d: BluetoothDevice, enabled: Boolean, onClick: () -> Unit) =
    Panel(onClick = if (enabled) onClick else null) {
        Column(Modifier.padding(16.dp)) {
            Text(d.name ?: d.address)
            Muted(stringResource(R.string.tap_to_print))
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
