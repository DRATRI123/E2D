package app.businessos.ui

import android.provider.OpenableColumns
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import app.businessos.R
import app.businessos.device.exportFolder
import app.businessos.device.readPicked
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.bos_core.BulkOutcome
import uniffi.bos_core.Choice
import uniffi.bos_core.CoreException
import uniffi.bos_core.ImportKind
import uniffi.bos_core.ImportOutcome
import uniffi.bos_core.ImportRun
import uniffi.bos_core.ImportSettings
import uniffi.bos_core.ImportTable
import uniffi.bos_core.importFields

private const val MAX_FILE = 10 * 1024 * 1024

@Composable
fun ImportScreen(onBack: () -> Unit, open: (String) -> Unit) {
    val app = LocalApp.current
    val context = LocalContext.current
    val action = rememberAction()
    var kind by remember { mutableStateOf(ImportKind.PRODUCTS) }
    // Never closed by hand: an import may still be reading it when the screen goes away.
    var table by remember { mutableStateOf<ImportTable?>(null) }
    var fileName by remember { mutableStateOf("") }
    var columns by remember { mutableStateOf<List<UInt?>>(emptyList()) }
    var tax by remember { mutableStateOf("GST5") }
    var includes by remember { mutableStateOf(true) }
    var result by remember { mutableStateOf<ImportOutcome?>(null) }
    var saved by remember { mutableStateOf(false) }
    var bills by remember { mutableStateOf<BulkOutcome?>(null) }
    val past by rememberLoad { read { taxCategories() to imports() } }

    fun use(t: ImportTable?, k: ImportKind) {
        columns = t?.guess(k).orEmpty()
        result = null
        bills = null
        saved = false
        kind = k
    }
    val pick = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) action.run {
            val t = withContext(Dispatchers.IO) { ImportTable.read(readPicked(context, uri, MAX_FILE)) }
            fileName = context.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
                ?.use { if (it.moveToFirst()) it.getString(0) else null } ?: "file"
            table = t
            use(t, kind)
        }
    }
    val settings = ImportSettings(columns, tax, includes)
    val lang = language()
    val fields = remember(kind, lang) { importFields(kind, lang) }
    val problem = stringResource(R.string.problem)
    FormScreen(stringResource(R.string.import_title), onBack) {
        Text(stringResource(R.string.import_text))
        Chips(
            listOf(ImportKind.PRODUCTS.name to stringResource(R.string.tab_products), ImportKind.PARTIES.name to stringResource(R.string.tab_parties),
                ImportKind.BILLS.name to stringResource(R.string.bulk_bills)),
            kind.name,
        ) { use(table, ImportKind.valueOf(it)) }
        SecondButton(stringResource(R.string.choose_file), enabled = !action.busy) { action.run { pick.launch(arrayOf("*/*")) } }
        ErrorBox(action.error)
        if (action.busy) Waiting()
        val t = table
        if (t != null) {
            val headers = remember(t) { t.headers() }
            Muted(stringResource(R.string.file_rows, fileName, t.rowCount().toLong()))
            Section(stringResource(R.string.match_columns))
            val none = Choice("", stringResource(R.string.not_in_file), stringResource(R.string.not_in_file))
            val choices = listOf(none) + headers.mapIndexed { i, h -> Choice("$i", h.ifEmpty { "${i + 1}" }, h.ifEmpty { "${i + 1}" }) }
            val first = remember(t) { t.sample(1u).firstOrNull().orEmpty() }
            fields.forEachIndexed { i, f ->
                val at = columns.getOrNull(i)?.toInt()
                PickField(f.title, choices, at?.toString() ?: "", at?.let { first.getOrNull(it) }?.ifEmpty { null }) { code ->
                    columns = columns.toMutableList().also { it[i] = code.toUIntOrNull() }
                    result = null
                    bills = null
                }
            }
            if (kind == ImportKind.PRODUCTS) {
                val taxes = (past as? Load.Ready)?.value?.first.orEmpty()
                PickField(stringResource(R.string.gst_rate), taxes, tax, stringResource(R.string.import_tax_help)) {
                    tax = it
                    result = null
                }
                SwitchRow(stringResource(R.string.price_includes_gst), includes) {
                    includes = it
                    result = null
                }
            }
            val r = result
            if (kind == ImportKind.BILLS) BulkBills(bills, saved, action, { action.run { bills = app.read { bulkBills(t, columns, false) } } }) {
                action.run {
                    bills = app.write { bulkBills(t, columns, true) }
                    saved = true
                }
            } else if (r == null) MainButton(stringResource(R.string.check_file), action) {
                action.run { result = app.read { importTable(kind, t, settings, null) } }
            } else ImportResult(r, saved) {
                if (!saved && r.added > 0u) MainButton(stringResource(R.string.import_now, r.added.toLong()), action) {
                    action.run {
                        result = app.write { importTable(kind, t, settings, fileName) }
                        saved = true
                    }
                }
                if (r.errors.isNotEmpty()) SecondButton(stringResource(R.string.save_error_rows), Modifier.fillMaxWidth()) {
                    action.run {
                        val reasons = r.errors.map { errorText(context, CoreException.Failed(it.code, it.detail)) }
                        withContext(Dispatchers.IO) {
                            File(exportFolder(context, app.demo), "errors-${fileName.substringBeforeLast('.')}.csv").writeBytes(t.errorFile(problem, r.errors, reasons))
                        }
                        app.changed()
                        open("downloads")
                    }
                }
            }
        }
        val runs = (past as? Load.Ready)?.value?.second.orEmpty()
        if (runs.isNotEmpty()) {
            Section(stringResource(R.string.earlier_imports))
            for (run in runs) PastImport(run)
        }
        Muted(stringResource(R.string.ask_accountant))
    }
}

/** Shows every bill before it is made. A bill that this file made before is not made again. */
@Composable
private fun BulkBills(o: BulkOutcome?, saved: Boolean, action: Action, onCheck: () -> Unit, onSave: () -> Unit) {
    val context = LocalContext.current
    Muted(stringResource(R.string.bulk_bills_help))
    if (o == null) return MainButton(stringResource(R.string.check_file), action, onClick = onCheck)
    val new = o.bills.count { !it.already }
    Panel {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            if (saved) StatusChip(stringResource(R.string.bulk_made, o.bills.count { it.number.isNotEmpty() && !it.already }), Tone.Good)
            for (e in o.errors.take(20)) Text(stringResource(R.string.row_error, e.row.toInt(), errorText(context, CoreException.Failed(e.code, e.detail))), color = MaterialTheme.colorScheme.error)
            for (b in o.bills.take(100)) {
                AmountRow(listOf(b.number, b.customer).filter { it.isNotEmpty() }.joinToString(" · ").ifEmpty { stringResource(R.string.walk_in) }, rupees(b.payable))
                if (b.already) Muted(stringResource(R.string.bulk_already))
            }
            if (!saved && new > 0) MainButton(stringResource(R.string.bulk_make, new), action, onClick = onSave)
        }
    }
}

@Composable
private fun ImportResult(r: ImportOutcome, saved: Boolean, actions: @Composable () -> Unit) {
    val context = LocalContext.current
    Panel {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            if (saved) StatusChip(stringResource(R.string.imported, r.added.toLong()), Tone.Good)
            else Text(stringResource(R.string.rows_good, r.added.toLong()))
            if (r.errors.isNotEmpty()) {
                StatusChip(stringResource(R.string.rows_wrong, r.errors.size), Tone.Bad)
                for (e in r.errors.take(20)) Muted(
                    stringResource(R.string.row_error, e.row.toInt(), errorText(context, CoreException.Failed(e.code, e.detail))),
                )
            }
            actions()
        }
    }
}

@Composable
private fun PastImport(run: ImportRun) {
    val app = LocalApp.current
    var undoing by remember { mutableStateOf(false) }
    var kept by remember { mutableStateOf<UInt?>(null) }
    Panel {
        Column(Modifier.padding(16.dp)) {
            Text(run.fileName)
            Muted(stringResource(R.string.rows_good, run.rows))
            kept?.takeIf { it > 0u }?.let { Muted(stringResource(R.string.undo_kept, it.toLong())) }
            if (run.undone) StatusChip(stringResource(R.string.undone), Tone.Plain)
            else TextButton({ undoing = true }) { Text(stringResource(R.string.undo_import)) }
        }
    }
    if (undoing) Ask(stringResource(R.string.undo_import), stringResource(R.string.undo_import), { undoing = false }, no = stringResource(R.string.keep), onYes = {
        kept = app.write { undoImport(run.id) }
    }) { Text(stringResource(R.string.undo_import_text)) }
}
