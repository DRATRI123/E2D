package app.businessos.ui

import android.content.Context
import android.text.format.DateFormat
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import app.businessos.AppState
import app.businessos.R
import app.businessos.device.copyChecked
import app.businessos.device.exportFolder
import app.businessos.device.shareFile
import java.io.File
import java.time.LocalDate
import java.util.Date
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.bos_core.ReportQuery
import uniffi.bos_core.ReportView

@Composable
fun ReportsScreen(onBack: () -> Unit, open: (String) -> Unit) {
    val lang = language()
    val state by rememberLoad(lang) { read { myReports(lang) } }
    Screen(stringResource(R.string.reports), onBack) { pad ->
        LazyColumn(Modifier.padding(pad)) {
            item { Loaded(state) {} }
            items((state as? Load.Ready)?.value.orEmpty(), key = { it.key }) { MenuRow(it.title) { open("report/${it.key}/month") } }
            item { Muted(stringResource(R.string.reports_help), Modifier.padding(16.dp)) }
        }
    }
}

/** Date and time for file names and for the line "made on". */
fun nowText(context: Context): String = Date().let { DateFormat.getDateFormat(context).format(it) + " " + DateFormat.getTimeFormat(context).format(it) }

private fun period(code: String, today: LocalDate): Pair<LocalDate, LocalDate> = when (code) {
    "today" -> today to today
    "week" -> today.minusDays(6) to today
    "last" -> today.withDayOfMonth(1).minusDays(1).let { it.withDayOfMonth(1) to it }
    "year" -> LocalDate.of(if (today.monthValue >= 4) today.year else today.year - 1, 4, 1) to today
    else -> today.withDayOfMonth(1) to today
}

@Composable
fun ReportScreen(key: String, start: String, party: String?, onBack: () -> Unit, open: (String) -> Unit) {
    val app = LocalApp.current
    val lang = language()
    val today by rememberLoad { LocalDate.parse(read { today() }) }
    val day = (today as? Load.Ready)?.value ?: return Screen("", onBack) { Loaded(today) {} }
    var chosen by rememberSaveable { mutableStateOf(start) }
    var from by rememberSaveable { mutableStateOf(period(start, day).first.toString()) }
    var to by rememberSaveable { mutableStateOf(period(start, day).second.toString()) }
    var compare by rememberSaveable { mutableStateOf(false) }
    var exporting by remember { mutableStateOf(false) }
    val query = ReportQuery(key, party, from, to, compare)
    val state by rememberLoad(query, lang) { read { report(query, lang) } }
    val r = (state as? Load.Ready)?.value
    Screen(r?.title.orEmpty(), onBack, actions = {
        if (r != null) TextButton({ exporting = true }) { Text(stringResource(R.string.export)) }
    }) { pad ->
        Column(Modifier.padding(pad)) {
            if (r?.hasPeriod != false) Column(Modifier.padding(horizontal = 16.dp)) {
                Chips(
                    listOf(
                        "today" to stringResource(R.string.today), "week" to stringResource(R.string.last_7_days),
                        "month" to stringResource(R.string.this_month), "last" to stringResource(R.string.last_month),
                        "year" to stringResource(R.string.this_year), "own" to stringResource(R.string.own_dates),
                    ), chosen,
                ) {
                    chosen = it
                    if (it != "own") period(it, day).let { p ->
                        from = p.first.toString()
                        to = p.second.toString()
                    }
                }
                if (chosen == "own") Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    Box(Modifier.weight(1f)) { DateField(stringResource(R.string.from), from) { from = it ?: from } }
                    Box(Modifier.weight(1f)) { DateField(stringResource(R.string.to), to) { to = it ?: to } }
                } else Muted(day(from) + " – " + day(to))
                if (party == null) FilterChip(compare, { compare = !compare }, { Text(stringResource(R.string.compare)) })
            }
            Loaded(state) { ReportTable(it, open) }
        }
    }
    if (exporting && r != null) ExportDialog(app, r.title, query, lang, { exporting = false }) { open("downloads") }
}

@Composable
private fun ReportTable(r: ReportView, open: (String) -> Unit) {
    val scale = LocalDensity.current.fontScale
    val widths = remember(r, scale) {
        r.columns.mapIndexed { i, c ->
            val longest = (r.rows.asSequence().take(200).map { it.cells[i].length } + (r.totals.getOrNull(i)?.length ?: 0)).max()
            (maxOf(longest, minOf(c.title.length, 12)) * 8 * scale + 20).coerceIn(64f, 220f * scale).dp
        }
    }
    val previous = stringResource(R.string.period_before)
    val style = MaterialTheme.typography.bodyMedium
    Box(Modifier.fillMaxSize().horizontalScroll(rememberScrollState())) {
        LazyColumn(Modifier.width(widths.fold(16.dp) { a, b -> a + b }).padding(horizontal = 8.dp)) {
            stickyHeader {
                Surface(color = MaterialTheme.colorScheme.surfaceVariant) {
                    Cells(r.columns.map { it.title }, r, widths, MaterialTheme.typography.labelMedium)
                }
            }
            if (r.totals.isNotEmpty()) item { Cells(r.totals, r, widths, style.copy(fontWeight = FontWeight.SemiBold)) }
            if (r.previous.isNotEmpty()) item {
                Column {
                    Muted(previous, Modifier.padding(horizontal = 8.dp))
                    Cells(r.previous, r, widths, style)
                }
            }
            itemsIndexed(r.rows) { _, row ->
                val id = row.id
                val go = when {
                    id == null -> null
                    r.link == "bill" || r.link == "product" || r.link == "party" || r.link == "payment" -> "${r.link}/$id"
                    else -> null
                }
                HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
                Cells(row.cells, r, widths, style, if (go == null) Modifier else Modifier.clickable { open(go) })
            }
            item {
                if (r.rows.isEmpty()) Muted(stringResource(R.string.no_entries), Modifier.width(280.dp).padding(16.dp))
                else if (r.rowCount.toLong() > r.rows.size) {
                    Muted(stringResource(R.string.first_rows, r.rows.size, r.rowCount.toLong()), Modifier.width(280.dp).padding(8.dp))
                }
                Muted(stringResource(R.string.this_phone_only), Modifier.width(280.dp).padding(8.dp))
            }
        }
    }
}

@Composable
private fun Cells(cells: List<String>, r: ReportView, widths: List<Dp>, style: TextStyle, modifier: Modifier = Modifier) =
    Row(modifier.heightIn(min = 44.dp).semantics(mergeDescendants = true) {}, verticalAlignment = androidx.compose.ui.Alignment.CenterVertically) {
        cells.forEachIndexed { i, text ->
            Text(
                text, Modifier.width(widths[i]).padding(horizontal = 6.dp, vertical = 6.dp), style = style,
                textAlign = if (r.columns[i].number) TextAlign.End else TextAlign.Start,
            )
        }
    }

@Composable
private fun ExportDialog(app: AppState, title: String, query: ReportQuery, lang: String, onClose: () -> Unit, onDone: () -> Unit) {
    val context = LocalContext.current
    AlertDialog(
        onDismissRequest = onClose,
        title = { Text(stringResource(R.string.export)) },
        text = {
            Column {
                for ((ending, name) in listOf("pdf" to "PDF", "xlsx" to "Excel", "csv" to "CSV")) MenuRow(name) {
                    val made = nowText(context)
                    val period = if (query.from == query.to) day(query.to) else day(query.from) + "_" + day(query.to)
                    app.export("$title $period.$ending") { reportFile(query, ending, lang, made, it) }
                    onClose()
                    onDone()
                }
                Muted(stringResource(R.string.export_help))
            }
        },
        confirmButton = { TextButton(onClose) { Text(stringResource(R.string.close)) } },
    )
}

/** Finished files. They stay inside the app until the owner shares, saves or deletes them. */
@Composable
fun DownloadsScreen(onBack: () -> Unit) {
    val app = LocalApp.current
    val context = LocalContext.current
    val lang = language()
    val action = rememberAction()
    val files by rememberLoad {
        withContext(Dispatchers.IO) { exportFolder(context, demo).listFiles(File::isFile).orEmpty().sortedByDescending { it.lastModified() } }
    }
    var chosen by remember { mutableStateOf<File?>(null) }
    val save = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("application/octet-stream")) { uri ->
        val file = chosen
        if (uri != null && file != null) action.run { copyChecked(context, file, uri) }
        chosen = null
    }
    var asking by remember { mutableStateOf<File?>(null) }
    val all = stringResource(R.string.all_data_file)
    Screen(stringResource(R.string.downloads), onBack) { pad ->
        LazyColumn(Modifier.padding(pad)) {
            item {
                Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    SecondButton(stringResource(R.string.export_all), Modifier.fillMaxWidth()) {
                        app.export("$all ${LocalDate.now()}.xlsx") { exportEverything(lang, it) }
                    }
                    Muted(stringResource(R.string.export_all_help))
                    ErrorBox(action.error)
                    for (j in app.jobs) {
                        val error = j.error
                        if (error == null) Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                            CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp)
                            Text(j.name)
                        } else Column {
                            ErrorBox(error)
                            TextButton({ app.jobs.remove(j) }) { Text(stringResource(R.string.remove)) }
                        }
                    }
                }
            }
            val list = (files as? Load.Ready)?.value
            if (list.isNullOrEmpty()) item {
                Loaded(files) { EmptyBox(R.drawable.ic_box, stringResource(R.string.nothing_here), stringResource(R.string.no_downloads_text)) }
            } else items(list, key = { it.name }) { f ->
                ListRow(f.name, "${f.length() / 1024 + 1} KB", { asking = f }) {}
            }
        }
    }
    asking?.let { f ->
        AlertDialog(
            onDismissRequest = { asking = null },
            title = { Text(f.name) },
            text = {
                Column {
                    MenuRow(stringResource(R.string.share)) {
                        shareFile(context, f, f.name)
                        asking = null
                    }
                    MenuRow(stringResource(R.string.save_on_phone)) {
                        chosen = f
                        asking = null
                        action.run { save.launch(f.name) }
                    }
                    MenuRow(stringResource(R.string.delete_file)) {
                        asking = null
                        action.run {
                            withContext(Dispatchers.IO) { f.delete() }
                            app.changed()
                        }
                    }
                }
            },
            confirmButton = { TextButton({ asking = null }) { Text(stringResource(R.string.close)) } },
        )
    }
}
