package app.businessos.ui

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Checkbox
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
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import app.businessos.R
import app.businessos.device.readPicked
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.bos_core.AccountRow
import uniffi.bos_core.BookEntry
import uniffi.bos_core.ChequeRow
import uniffi.bos_core.Choice
import uniffi.bos_core.ImportTable
import uniffi.bos_core.StatementLine
import uniffi.bos_core.StatementResult

private const val MAX_BANK_FILE = 10 * 1024 * 1024

/** Every line of the bank gets its entry in the books. What stays open is a mistake or still on the way. */
@Composable
fun BankMatchScreen(onBack: () -> Unit) {
    val app = LocalApp.current
    val context = LocalContext.current
    val lang = language()
    val action = rememberAction()
    val state by rememberLoad(lang) { read { accounts(lang).filter { it.money && it.code != "1000" && it.code != "1040" } } }
    val accounts = (state as? Load.Ready)?.value.orEmpty()
    var chosen by rememberSaveable { mutableStateOf("") }
    val account = chosen.ifEmpty { accounts.firstOrNull()?.id.orEmpty() }
    var open by rememberSaveable { mutableStateOf(true) }
    var file by remember { mutableStateOf<ImportTable?>(null) }
    var result by remember { mutableStateOf<StatementResult?>(null) }
    var line by remember { mutableStateOf<StatementLine?>(null) }
    var ways by remember { mutableStateOf(false) }
    val lines by rememberLoad(account, open) { if (account.isEmpty()) null else read {
        Triple(bankState(account), statementLines(account, open, 300u), if (open) openEntries(account, 200u) else emptyList())
    } }
    val pick = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) action.run {
            val t = withContext(Dispatchers.IO) { ImportTable.read(readPicked(context, uri, MAX_BANK_FILE)) }
            result = app.read { importStatement(account, t, false) }
            file = t
        }
    }
    Screen(stringResource(R.string.bank_matching), onBack, actions = {
        TextButton({ ways = true }) { Text(stringResource(R.string.method_accounts)) }
    }) { pad ->
        LazyColumn(Modifier.padding(pad)) {
            item {
                Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Loaded(state) { Chips(accounts.map { it.id to it.name }, account) { chosen = it } }
                    Muted(stringResource(R.string.bank_matching_long))
                    SecondButton(stringResource(R.string.read_bank_file), enabled = !action.busy && account.isNotEmpty()) { action.run { pick.launch(arrayOf("*/*")) } }
                    ErrorBox(action.error)
                    (lines as? Load.Ready)?.value?.first?.let { s ->
                        AmountRow(stringResource(R.string.balance_in_books), rupees(s.bookBalance), strong = true)
                        AmountRow(stringResource(R.string.open_bank_lines, s.openLines), rupees(s.openLinesPaise))
                        AmountRow(stringResource(R.string.open_book_entries, s.openEntries), rupees(s.openEntriesPaise))
                    }
                    Chips(listOf("open" to stringResource(R.string.still_open), "all" to stringResource(R.string.all)), if (open) "open" else "all") { open = it == "open" }
                }
            }
            val rows = (lines as? Load.Ready)?.value?.second.orEmpty()
            val waiting = (lines as? Load.Ready)?.value?.third.orEmpty()
            if (rows.isEmpty() && waiting.isEmpty()) item { Loaded(lines) { Muted(stringResource(R.string.no_bank_lines), Modifier.padding(16.dp)) } }
            items(rows, key = { it.id }) { l ->
                ListRow(l.details.ifEmpty { "—" }, day(l.date), { line = l }) {
                    Text(rupees(l.amountPaise))
                    when {
                        l.matched.isNotEmpty() -> StatusChip(stringResource(R.string.matched), Tone.Good)
                        l.suggestion != null -> StatusChip(stringResource(R.string.found_one), Tone.Warn)
                        else -> StatusChip(stringResource(R.string.status_open), Tone.Plain)
                    }
                }
            }
            if (waiting.isNotEmpty()) item { Column(Modifier.padding(horizontal = 16.dp)) { Section(stringResource(R.string.open_book_entries, waiting.size.toLong())) } }
            items(waiting, key = { "book-" + it.id }) { e ->
                Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 10.dp)) {
                    Column(Modifier.weight(1f).padding(end = 12.dp)) {
                        Text(e.partyName.ifEmpty { e.number.ifEmpty { "—" } })
                        Muted(listOf(day(e.date), e.number, e.reference).filter { it.isNotEmpty() }.joinToString(" · "))
                    }
                    Text(rupees(e.amountPaise))
                }
            }
        }
    }
    val r = result
    val table = file
    if (r != null && table != null) Ask(stringResource(R.string.read_bank_file), stringResource(R.string.save), { file = null }, enabled = r.added > 0u, onYes = {
        app.write { importStatement(account, table, true) }
        file = null
    }) {
        Text(stringResource(R.string.bank_new_lines, r.added.toLong()))
        if (r.known > 0u) Muted(stringResource(R.string.bank_known_lines, r.known.toLong()))
        if (r.badRows.isNotEmpty()) Text(stringResource(R.string.bank_bad_rows, r.badRows.take(10).joinToString { (it + 1u).toString() }), color = LocalWarning.current)
    }
    line?.let { l -> LineDialog(l, account) { line = null } }
    if (ways) MethodAccounts(accounts) { ways = false }
}

@Composable
private fun entryText(e: BookEntry) =
    listOf(day(e.date), e.number, e.partyName, e.reference, rupees(e.amountPaise)).filter { it.isNotEmpty() }.joinToString(" · ")

@Composable
private fun LineDialog(l: StatementLine, account: String, onClose: () -> Unit) {
    val app = LocalApp.current
    val lang = language()
    val action = rememberAction()
    val state by rememberLoad(l.id) { read { openEntries(account, 200u) to accounts(lang).filter { !it.protected && it.id != account } } }
    var chosen by remember { mutableStateOf(setOfNotNull(l.suggestion?.id)) }
    var booking by remember { mutableStateOf(false) }
    var other by rememberSaveable { mutableStateOf("") }
    var notes by rememberSaveable { mutableStateOf(l.details) }
    fun go(block: suspend () -> Unit) = action.run {
        block()
        onClose()
    }
    AlertDialog(
        onDismissRequest = onClose,
        title = { Text(rupees(l.amountPaise)) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), Arrangement.spacedBy(8.dp)) {
                Muted(day(l.date) + " · " + l.details)
                if (l.matched.isNotEmpty()) for (e in l.matched) Text(entryText(e))
                else if (booking) {
                    Text(stringResource(R.string.book_line_text))
                    val rows = (state as? Load.Ready)?.value?.second.orEmpty()
                    PickField(stringResource(R.string.account), rows.map { Choice(it.id, it.name, it.name) }, other) { other = it }
                    Field(notes, { notes = it }, stringResource(R.string.notes))
                } else Loaded(state) { (entries, _) ->
                    Column {
                        // Same direction only: money in cannot be money out.
                        val fit = entries.filter { (it.amountPaise > 0) == (l.amountPaise > 0) }.sortedByDescending { it.amountPaise == l.amountPaise }
                        if (fit.isEmpty()) Muted(stringResource(R.string.no_fitting_entry))
                        for (e in fit.take(60)) Row(
                            Modifier.fillMaxWidth().heightIn(min = 48.dp).toggleable(e.id in chosen, role = Role.Checkbox) { chosen = if (it) chosen + e.id else chosen - e.id },
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Checkbox(e.id in chosen, null)
                            Text(entryText(e), Modifier.padding(start = 8.dp))
                        }
                        val sum = entries.filter { it.id in chosen }.sumOf { it.amountPaise }
                        if (chosen.isNotEmpty() && sum != l.amountPaise) Text(stringResource(R.string.chosen_sum, rupees(sum)), color = LocalWarning.current)
                    }
                }
                ErrorBox(action.error)
            }
        },
        confirmButton = {
            when {
                l.matched.isNotEmpty() -> TextButton({ go { app.write { unmatchLine(l.id) } } }, enabled = !action.busy) { Text(stringResource(R.string.take_match_away)) }
                booking -> Button({ go { app.write { bookLine(l.id, other, notes) } } }, enabled = !action.busy && other.isNotEmpty()) { Text(stringResource(R.string.save)) }
                else -> Button({ go { app.write { matchLine(l.id, chosen.toList()) } } }, enabled = !action.busy && chosen.isNotEmpty()) { Text(stringResource(R.string.match)) }
            }
        },
        dismissButton = {
            if (l.matched.isEmpty() && !booking) TextButton({ booking = true }) { Text(stringResource(R.string.not_in_books)) }
            else TextButton(onClose) { Text(stringResource(R.string.close)) }
        },
    )
}

/** Which account the money of UPI, card and transfers goes to. */
@Composable
private fun MethodAccounts(accounts: List<AccountRow>, onClose: () -> Unit) {
    val app = LocalApp.current
    val state by rememberLoad { read { methodAccounts() } }
    val old = (state as? Load.Ready)?.value ?: return
    var now by remember(old) { mutableStateOf(old.associate { it.method to it.account }) }
    val usual = stringResource(R.string.usual_account)
    val choices = listOf(Choice("", usual, usual)) + accounts.map { Choice(it.id, it.name, it.name) }
    Ask(stringResource(R.string.method_accounts), stringResource(R.string.save), onClose, now, onYes = {
        app.write { for (m in listOf("upi", "bank", "card")) setMethodAccount(m, now[m].orEmpty()) }
    }) {
        Muted(stringResource(R.string.method_accounts_help))
        for (m in listOf("upi", "bank", "card")) PickField(methodName(m), choices, now[m].orEmpty()) { now = now + (m to it) }
    }
}

@Composable
fun ChequesScreen(onBack: () -> Unit, open: (String) -> Unit) {
    val app = LocalApp.current
    val lang = language()
    var waiting by rememberSaveable { mutableStateOf(true) }
    val state by rememberLoad(waiting) { read { cheques(waiting, 300u) } }
    var clearing by remember { mutableStateOf<ChequeRow?>(null) }
    Screen(stringResource(R.string.cheques), onBack) { pad ->
        LazyColumn(Modifier.padding(pad)) {
            item {
                Column(Modifier.padding(horizontal = 16.dp)) {
                    Chips(listOf("open" to stringResource(R.string.waiting), "all" to stringResource(R.string.all)), if (waiting) "open" else "all") { waiting = it == "open" }
                    Muted(stringResource(R.string.cheques_long))
                }
            }
            val rows = (state as? Load.Ready)?.value
            if (rows.isNullOrEmpty()) item { Loaded(state) { EmptyBox(R.drawable.ic_bill, stringResource(R.string.nothing_here), stringResource(R.string.no_cheques)) } }
            else items(rows, key = { it.paymentId }) { c ->
                ListRow(c.partyName.ifEmpty { c.number }, listOf(day(c.chequeDate), c.reference, c.number).filter { it.isNotEmpty() }.joinToString(" · "), {
                    if (c.state == "waiting") clearing = c else open("payment/${c.paymentId}")
                }) {
                    Text((if (c.incoming) "" else "− ") + rupees(c.amountPaise))
                    when (c.state) {
                        "waiting" -> StatusChip(stringResource(R.string.waiting), Tone.Warn)
                        "cleared" -> StatusChip(stringResource(R.string.cleared), Tone.Good)
                        else -> StatusChip(stringResource(R.string.bounced), Tone.Bad)
                    }
                }
            }
        }
    }
    clearing?.let { c ->
        val accounts by rememberLoad { read { accounts(lang).filter { it.money && it.code != "1000" && it.code != "1040" } } }
        var account by rememberSaveable { mutableStateOf("") }
        var date by rememberSaveable { mutableStateOf<String?>(null) }
        Ask(stringResource(R.string.cheque_cleared), stringResource(R.string.save), { clearing = null }, account + date, onYes = {
            app.write { clearCheque(c.paymentId, account.ifEmpty { null }, date) }
        }) {
            Text(rupees(c.amountPaise) + " · " + c.partyName)
            val usual = stringResource(R.string.usual_account)
            PickField(stringResource(R.string.bank_account), listOf(Choice("", usual, usual)) + (accounts as? Load.Ready)?.value.orEmpty().map { Choice(it.id, it.name, it.name) }, account) { account = it }
            DateField(stringResource(R.string.date), date, stringResource(R.string.empty_is_today), canClear = true) { date = it }
            Muted(stringResource(R.string.bounced_help))
            TextButton({
                clearing = null
                open("payment/${c.paymentId}")
            }) { Text(stringResource(R.string.see_payment)) }
        }
    }
}
