package app.businessos.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import app.businessos.R
import app.businessos.device.CAN_SCAN
import app.businessos.device.Scanner
import app.businessos.device.device
import app.businessos.device.exportFolder
import app.businessos.device.language
import java.io.File
import java.time.LocalDate
import uniffi.bos_core.Choice
import uniffi.bos_core.Core
import uniffi.bos_core.CoreException
import uniffi.bos_core.GovernmentNumber
import uniffi.bos_core.GstProblem
import uniffi.bos_core.GstSettings
import uniffi.bos_core.ShipTo
import uniffi.bos_core.states

private data class Span(val from: String, val to: String)

/** The last finished periods and the running one, newest first. */
private fun spans(today: LocalDate, quarterly: Boolean): List<Span> {
    val step = if (quarterly) 3L else 1L
    var first = today.withDayOfMonth(1)
    if (quarterly) while (first.monthValue % 3 != 1) first = first.minusMonths(1)
    return (0L until if (quarterly) 6 else 14).map { first.minusMonths(it * step) }.map { Span(it.toString(), it.plusMonths(step).minusDays(1).toString()) }
}

@Composable
fun GstScreen(onBack: () -> Unit, open: (String) -> Unit) {
    val app = LocalApp.current
    val action = rememberAction()
    val state by rememberLoad { read { Triple(business(), gstSettings(), gstReturns(60u)) to today() } }
    Screen(stringResource(R.string.gst_returns), onBack) { pad ->
        val ready = (state as? Load.Ready)?.value
        LazyColumn(Modifier.padding(pad)) {
            item {
                Loaded(state) { (all, _) ->
                    val (b, s, _) = all
                    Column(Modifier.padding(horizontal = 16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Text(stringResource(R.string.ask_accountant), color = LocalWarning.current)
                        Muted(stringResource(R.string.gst_returns_long))
                        if (b?.registration != "regular" || b.gstin.isEmpty()) {
                            Text(stringResource(R.string.gst_only_regular))
                            SecondButton(stringResource(R.string.company_details)) { open("company") }
                        } else {
                            fun save(new: GstSettings) = action.run { app.write { setGstSettings(new) } }
                            SwitchRow(stringResource(R.string.over_5_crore), s.over5Crore, stringResource(R.string.over_5_crore_help)) { save(s.copy(over5Crore = it, over10Crore = s.over10Crore && it)) }
                            if (s.over5Crore) SwitchRow(stringResource(R.string.over_10_crore), s.over10Crore, stringResource(R.string.over_10_crore_help)) { save(s.copy(over10Crore = it)) }
                            SwitchRow(stringResource(R.string.quarterly), s.quarterly, stringResource(R.string.quarterly_help)) { save(s.copy(quarterly = it)) }
                            ErrorBox(action.error)
                            Section(stringResource(R.string.periods))
                        }
                    }
                }
            }
            val (all, today) = ready ?: return@LazyColumn
            if (all.first?.registration != "regular") return@LazyColumn
            items(spans(LocalDate.parse(today), all.second.quarterly), key = { it.from }) { p ->
                val made = all.third.filter { it.from == p.from && it.to == p.to }
                ListRow(day(p.from) + " – " + day(p.to), "", { open("gst/${p.from}/${p.to}") }) {
                    for ((form, name) in listOf("gstr1" to "GSTR-1", "gstr3b" to "GSTR-3B")) {
                        if (made.any { it.form == form && it.ackNumber.isNotEmpty() }) StatusChip("$name: " + stringResource(R.string.filed), Tone.Good)
                    }
                    if (p.to >= today) StatusChip(stringResource(R.string.still_running), Tone.Plain)
                }
            }
        }
    }
}

@Composable
fun GstPeriodScreen(from: String, to: String, onBack: () -> Unit, open: (String) -> Unit) {
    val app = LocalApp.current
    val lang = language()
    val action = rememberAction()
    var form by rememberSaveable { mutableStateOf("gstr1") }
    var filing by remember { mutableStateOf(false) }
    val state by rememberLoad(form, lang) {
        read {
            val one = if (form == "gstr1") gstr1(from, to, lang) else null
            Triple(one, one?.summary ?: gstr3b(from, to, lang), gstReturns(200u).find { it.form == form && it.from == from && it.to == to })
        }
    }
    val ready = (state as? Load.Ready)?.value
    Screen(day(from) + " – " + day(to), onBack) { pad ->
        LazyColumn(Modifier.padding(pad), contentPadding = PaddingValues(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            item {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Chips(listOf("gstr1" to "GSTR-1", "gstr3b" to "GSTR-3B"), form) { form = it }
                    Text(stringResource(R.string.ask_accountant), color = LocalWarning.current)
                    Loaded(state) { (one, _, done) ->
                        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                            val bad = one?.problems.orEmpty()
                            if (bad.isNotEmpty()) {
                                StatusChip(stringResource(R.string.problems_found, bad.size), Tone.Bad)
                                Problems(bad.take(30))
                            }
                            if (one != null) {
                                MainButton(stringResource(R.string.make_gstr1_file), action, enabled = bad.isEmpty()) {
                                    app.export(one.fileName) { gstr1File(from, to, it) }
                                    open("downloads")
                                }
                                Muted(stringResource(R.string.gstr1_file_help))
                            } else Muted(stringResource(R.string.gstr3b_help))
                            // "Filed" is shown only with the number that the portal gave.
                            if (done != null && done.ackNumber.isNotEmpty()) {
                                StatusChip(stringResource(R.string.filed), Tone.Good)
                                Muted(done.ackNumber + (done.filedOn?.let { " · " + day(it) } ?: ""))
                            } else SecondButton(stringResource(R.string.i_filed_it)) { filing = true }
                        }
                    }
                }
            }
            val table = ready?.second ?: return@LazyColumn
            items(table.rows) { row ->
                Panel {
                    Column(Modifier.padding(12.dp)) {
                        Text(row.cells.first(), style = MaterialTheme.typography.titleSmall)
                        for (i in 1 until table.columns.size) if (row.cells[i].isNotEmpty()) AmountRow(table.columns[i].title, row.cells[i])
                    }
                }
            }
            item { Muted(stringResource(R.string.this_phone_only)) }
        }
    }
    if (filing) {
        var ack by rememberSaveable { mutableStateOf("") }
        var on by rememberSaveable { mutableStateOf<String?>(null) }
        Ask(stringResource(R.string.i_filed_it), stringResource(R.string.save), { filing = false }, ack + on, onYes = {
            val date = on ?: app.read { today() }
            app.write { returnFiled(form, from, to, ack, date) }
        }) {
            Muted(stringResource(R.string.ack_help))
            Field(ack, { ack = it.uppercase() }, stringResource(R.string.ack_number), caps = KeyboardCapitalization.Characters)
            DateField(stringResource(R.string.filed_on), on, stringResource(R.string.empty_is_today), canClear = true) { on = it }
        }
    }
}

/** What the portal would refuse, each with the document it is about. */
@Composable
fun Problems(rows: List<GstProblem>) {
    val context = device()
    Panel {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            for (p in rows) {
                val who = when (p.detail) {
                    "seller" -> stringResource(R.string.your_shop)
                    "buyer" -> stringResource(R.string.customer)
                    else -> p.detail
                }
                Text(listOf(p.document, who, errorText(context, CoreException.Failed(p.code, ""))).filter { it.isNotEmpty() }.joinToString(" · "))
            }
        }
    }
}

private val PURPOSES = listOf(
    "supply" to R.string.purpose_supply, "export" to R.string.purpose_export, "job_work" to R.string.purpose_job_work, "own_use" to R.string.purpose_own_use,
    "exhibition" to R.string.purpose_exhibition, "line_sales" to R.string.purpose_line_sales, "not_known" to R.string.purpose_not_known, "others" to R.string.purpose_others,
)
private val MODES = listOf("" to R.string.mode_later, "road" to R.string.mode_road, "rail" to R.string.mode_rail, "air" to R.string.mode_air, "ship" to R.string.mode_ship)

/** E-invoice, transport and e-way bill of one document. The numbers always come from the government portal. */
@Composable
fun GstPapersScreen(id: String, onBack: () -> Unit, open: (String) -> Unit) {
    val state by rememberLoad(id) { read { Triple(gstPapers(id), bill(id, "en").row, packs()) } }
    val title = stringResource(R.string.eway_and_einvoice)
    val (papers, row, _) = (state as? Load.Ready)?.value ?: return FormScreen(title, onBack) { Loaded(state) {} }
    val app = LocalApp.current
    val action = rememberAction()
    val context = device()
    var problems by remember { mutableStateOf(listOf<GstProblem>()) }
    var writing by remember { mutableStateOf<GovernmentNumber?>(null) }
    var t by remember { mutableStateOf(papers.transport) }
    var km by rememberSaveable { mutableStateOf(if (papers.transport.distanceKm == 0L) "" else papers.transport.distanceKm.toString()) }
    ClearErrorOn(action, t, km)
    suspend fun save() {
        val new = t.copy(distanceKm = km.toLongOrNull() ?: 0)
        app.write { saveTransport(id, new) }
    }
    fun make(kind: String, build: suspend (String) -> List<GstProblem>) = action.run {
        problems = listOf()
        val name = kind + "_" + row.number.replace(Regex("[^A-Za-z0-9-]"), "-") + ".json"
        problems = build(name)
        if (problems.isEmpty()) open("downloads")
    }
    suspend fun file(name: String, write: Core.(String) -> List<GstProblem>): List<GstProblem> {
        val out = File(exportFolder(context, app.demo), name)
        val bad = app.read { write(out.path) }
        if (bad.isEmpty()) app.changed()
        return bad
    }
    FormScreen("$title · ${row.number}", onBack) {
        Text(stringResource(R.string.ask_accountant), color = LocalWarning.current)
        ErrorBox(action.error)
        if (problems.isNotEmpty()) {
            StatusChip(stringResource(R.string.please_check), Tone.Bad)
            Problems(problems)
        }
        for (n in papers.numbers) Panel(onClick = { writing = n }) {
            Column(Modifier.padding(16.dp)) {
                Text(stringResource(if (n.kind == "irn") R.string.irn else R.string.eway_number), style = MaterialTheme.typography.titleSmall)
                Text(n.number)
                n.validUntil?.let { Muted(stringResource(R.string.valid_until) + ": " + day(it)) }
                if (n.cancelled) StatusChip(stringResource(R.string.cancelled), Tone.Bad)
            }
        }
        val has = { kind: String -> papers.numbers.any { it.kind == kind && !it.cancelled } }
        if (papers.einvoicePossible) {
            Section(stringResource(R.string.einvoice))
            Muted(stringResource(R.string.einvoice_help))
            SecondButton(stringResource(R.string.make_einvoice_file), enabled = !action.busy) { make("einvoice") { file(it) { path -> einvoiceFile(listOf(id), path) } } }
            if (!has("irn")) TextButton({ writing = GovernmentNumber("irn", "", "", null, null, "", false) }) { Text(stringResource(R.string.write_irn)) }
        }
        if (papers.ewayPossible) {
            Section(stringResource(R.string.eway_bill))
            if (papers.ewayLikely) Text(stringResource(R.string.eway_likely), color = LocalWarning.current)
            Muted(stringResource(R.string.eway_help))
            PickField(stringResource(R.string.purpose), PURPOSES.map { (c, n) -> stringResource(n).let { Choice(c, it, it) } }, t.purpose) { t = t.copy(purpose = it) }
            Chips(MODES.map { it.first to stringResource(it.second) }, t.mode) { t = t.copy(mode = it) }
            if (t.mode == "road") Field(t.vehicleNo, { t = t.copy(vehicleNo = it.uppercase()) }, stringResource(R.string.vehicle_no), caps = KeyboardCapitalization.Characters)
            Field(t.transporterName, { t = t.copy(transporterName = it) }, stringResource(R.string.transporter))
            Field(t.transporterId, { t = t.copy(transporterId = it.uppercase()) }, stringResource(R.string.transporter_id), caps = KeyboardCapitalization.Characters)
            Field(t.docNo, { t = t.copy(docNo = it) }, stringResource(R.string.transport_paper), caps = KeyboardCapitalization.Characters)
            DateField(stringResource(R.string.transport_paper_date), t.docDate, canClear = true) { t = t.copy(docDate = it) }
            Field(km, { km = it.filter(Char::isDigit).take(4) }, stringResource(R.string.distance_km), type = KeyboardType.Number, help = stringResource(R.string.distance_help))
            SwitchRow(stringResource(R.string.other_address), t.shipTo != null) { t = t.copy(shipTo = if (it) ShipTo("", "", "", "", "") else null) }
            t.shipTo?.let { s -> ShipToFields(s) { t = t.copy(shipTo = it) } }
            SecondButton(stringResource(R.string.save), enabled = !action.busy) { action.run { save() } }
            SecondButton(stringResource(R.string.make_eway_file), enabled = !action.busy) {
                make("eway") { name ->
                    save()
                    file(name) { path -> ewayFile(id, path) }
                }
            }
            if (!has("eway_bill")) TextButton({ writing = GovernmentNumber("eway_bill", "", "", null, null, "", false) }) { Text(stringResource(R.string.write_eway)) }
        }
        if (!papers.einvoicePossible && !papers.ewayPossible) Text(stringResource(R.string.no_gst_papers))
    }
    writing?.let { n -> NumberDialog(id, n) { writing = null } }
}

@Composable
private fun ShipToFields(s: ShipTo, onChange: (ShipTo) -> Unit) {
    Field(s.name, { onChange(s.copy(name = it)) }, stringResource(R.string.name))
    Field(s.address, { onChange(s.copy(address = it)) }, stringResource(R.string.address), lines = 3)
    Field(s.city, { onChange(s.copy(city = it)) }, stringResource(R.string.city))
    Field(s.pin, { onChange(s.copy(pin = it.filter(Char::isDigit).take(6))) }, stringResource(R.string.pin_code), type = KeyboardType.Number)
    PickField(stringResource(R.string.state), remember { states() }, s.stateCode) { onChange(s.copy(stateCode = it)) }
}

@Composable
private fun NumberDialog(id: String, old: GovernmentNumber, onClose: () -> Unit) {
    val app = LocalApp.current
    val irn = old.kind == "irn"
    var number by rememberSaveable { mutableStateOf(old.number) }
    var ack by rememberSaveable { mutableStateOf(old.ackNumber) }
    var date by rememberSaveable { mutableStateOf(old.date) }
    var until by rememberSaveable { mutableStateOf(old.validUntil) }
    var qr by rememberSaveable { mutableStateOf(old.signedQr) }
    var cancelled by rememberSaveable { mutableStateOf(old.cancelled) }
    var scanning by remember { mutableStateOf(false) }
    if (scanning) return Scanner({ scanning = false }) { if (irn) qr = it else number = it.filter(Char::isDigit).take(12) }
    Ask(stringResource(if (irn) R.string.irn else R.string.eway_number), stringResource(R.string.save), onClose, number + ack + date + until + qr, onYes = {
        app.write { saveGovernmentNumber(id, GovernmentNumber(old.kind, number, ack, date, until, qr, cancelled)) }
    }) {
        Muted(stringResource(R.string.number_from_portal))
        Field(number, { number = it.trim() }, stringResource(if (irn) R.string.irn else R.string.eway_number), type = if (irn) KeyboardType.Text else KeyboardType.Number, caps = KeyboardCapitalization.None)
        if (irn) Field(ack, { ack = it.filter(Char::isDigit) }, stringResource(R.string.irn_ack), type = KeyboardType.Number)
        DateField(stringResource(R.string.date), date, canClear = true) { date = it }
        if (irn) Field(qr, { qr = it }, stringResource(R.string.signed_qr), caps = KeyboardCapitalization.None, lines = 3, help = stringResource(R.string.signed_qr_help))
        else DateField(stringResource(R.string.valid_until), until, canClear = true) { until = it }
        if (CAN_SCAN) TextButton({ scanning = true }) { Text(stringResource(R.string.scan_code)) }
        if (old.number.isNotEmpty()) SwitchRow(stringResource(R.string.cancelled_on_portal), cancelled) { cancelled = it }
    }
}
