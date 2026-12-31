package app.businessos.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import app.businessos.R
import app.businessos.device.language
import kotlin.math.abs
import uniffi.bos_core.AccountRow
import uniffi.bos_core.Choice
import uniffi.bos_core.VoucherInput
import uniffi.bos_core.VoucherKind
import uniffi.bos_core.VoucherLine
import uniffi.bos_core.VoucherRow
import uniffi.bos_core.YearRow
import uniffi.bos_core.parseNumber
import uniffi.bos_core.reportNames

/** The place for the accountant: accounts, own entries, bank, closed periods and years. */
@Composable
fun BooksScreen(onBack: () -> Unit, open: (String) -> Unit) = Screen(stringResource(R.string.books), onBack) { pad ->
    LazyColumn(Modifier.padding(pad)) {
        item {
            Column {
                MenuRow(stringResource(R.string.accounts), stringResource(R.string.accounts_help)) { open("accounts") }
                MenuRow(stringResource(R.string.entries), stringResource(R.string.entries_help)) { open("vouchers") }
                MenuRow(stringResource(R.string.bank_matching), stringResource(R.string.bank_matching_help)) { open("reconcile") }
                MenuRow(stringResource(R.string.cheques), stringResource(R.string.cheques_help)) { open("cheques") }
                MenuRow(stringResource(R.string.years), stringResource(R.string.years_help)) { open("years") }
                for (r in listOf("trial-balance", "profit-loss", "balance-sheet", "cash-flow", "day-book")) MenuRow(reportTitle(r)) { open("report/$r/year") }
                Muted(stringResource(R.string.ask_accountant), Modifier.padding(16.dp))
            }
        }
    }
}

@Composable
fun reportTitle(key: String): String {
    val lang = language()
    return remember(key, lang) { reportNames(lang).find { it.key == key }?.title ?: key }
}

private val KINDS = listOf(
    "asset" to R.string.kind_asset, "liability" to R.string.kind_liability, "equity" to R.string.kind_equity,
    "income" to R.string.kind_income, "expense" to R.string.kind_expense,
)

/** Plus means money in a "have" account and minus in an "owe" account, so the sign is shown for people. */
private fun AccountRow.shown() = if (kind == "asset" || kind == "expense") balancePaise else -balancePaise

@Composable
fun AccountsScreen(onBack: () -> Unit) {
    val lang = language()
    val state by rememberLoad(lang) { read { accounts(lang) } }
    var editing by remember { mutableStateOf<AccountRow?>(null) }
    val new = AccountRow("", "", "", "asset", false, true, false, "", 0)
    Screen(stringResource(R.string.accounts), onBack, actions = {
        IconButton({ editing = new }) { Icon(Icons.Filled.Add, stringResource(R.string.add_account)) }
    }) { pad ->
        LazyColumn(Modifier.padding(pad)) {
            val rows = (state as? Load.Ready)?.value
            if (rows == null) item { Loaded(state) {} }
            for ((kind, name) in KINDS) {
                val part = rows.orEmpty().filter { it.kind == kind }
                if (part.isEmpty()) continue
                item(key = kind) { Column(Modifier.padding(horizontal = 16.dp)) { Section(stringResource(name)) } }
                items(part, key = { it.id }) { a ->
                    ListRow(a.name, listOf(a.code, if (a.last4.isEmpty()) "" else "•••• " + a.last4).filter { it.isNotEmpty() }.joinToString(" · "), { if (!a.builtIn) editing = a }) {
                        Text(rupees(a.shown()))
                    }
                }
            }
        }
    }
    editing?.let { a -> AccountDialog(a) { editing = null } }
}

@Composable
private fun AccountDialog(a: AccountRow, onClose: () -> Unit) {
    val app = LocalApp.current
    val action = rememberAction()
    var name by rememberSaveable { mutableStateOf(a.name) }
    var kind by rememberSaveable { mutableStateOf(if (a.money) "money" else a.kind) }
    var last4 by rememberSaveable { mutableStateOf(a.last4) }
    Ask(stringResource(if (a.id.isEmpty()) R.string.add_account else R.string.accounts), stringResource(R.string.save), onClose, name + kind + last4, onYes = {
        app.write { saveAccount(a.id.ifEmpty { newId() }, name, if (kind == "money") "asset" else kind, kind == "money", if (kind == "money") last4 else "") }
    }) {
        Field(name, { name = it }, stringResource(R.string.name))
        if (a.id.isEmpty()) Chips(listOf("money" to stringResource(R.string.kind_money)) + KINDS.map { it.first to stringResource(it.second) }, kind) { kind = it }
        if (kind == "money") Field(last4, { last4 = it.filter(Char::isDigit).take(4) }, stringResource(R.string.last4), type = KeyboardType.Number, help = stringResource(R.string.last4_help))
        if (a.id.isNotEmpty()) TextButton({
            action.run {
                app.write { hideAccount(a.id) }
                onClose()
            }
        }) { Text(stringResource(R.string.remove)) }
        ErrorBox(action.error)
    }
}

@Composable
fun VouchersScreen(onBack: () -> Unit, open: (String) -> Unit) {
    val app = LocalApp.current
    val lang = language()
    val rows = rememberPaged<VoucherRow>(lang) { last -> read { vouchers(last?.id, PAGE.toUInt(), lang) } }
    var cancelling by remember { mutableStateOf<VoucherRow?>(null) }
    Screen(stringResource(R.string.entries), onBack, actions = {
        IconButton({ open("newvoucher") }) { Icon(Icons.Filled.Add, stringResource(R.string.new_entry)) }
    }) { pad ->
        LazyColumn(Modifier.padding(pad)) {
            pagedRows(rows, {
                EmptyBox(R.drawable.ic_bill, stringResource(R.string.nothing_here), stringResource(R.string.entries_help), stringResource(R.string.new_entry) to { open("newvoucher") })
            }) { v ->
                Panel(Modifier.padding(horizontal = 16.dp, vertical = 4.dp)) {
                    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        Muted(day(v.date) + " · " + v.number)
                        for (l in v.lines) AmountRow(l.name, (if (l.amountPaise > 0) stringResource(R.string.debit) else stringResource(R.string.credit)) + " " + rupees(abs(l.amountPaise)))
                        if (v.notes.isNotEmpty()) Muted(v.notes)
                        if (v.cancelled) {
                            StatusChip(stringResource(R.string.cancelled), Tone.Bad)
                            if (v.cancelReason.isNotEmpty()) Muted(v.cancelReason)
                        } else if (v.kind in listOf("journal", "contra", "opening")) TextButton({ cancelling = v }) { Text(stringResource(R.string.cancel_document)) }
                    }
                }
            }
        }
    }
    cancelling?.let { v ->
        AskReason(stringResource(R.string.cancel_document), stringResource(R.string.cancel_entry_text), { cancelling = null }) { app.write { cancelVoucher(v.id, it) } }
    }
}

private data class Side(val account: String, val debit: Boolean, val amount: String)

private val SidesSaver = listSaver<List<Side>, String>(
    { l -> l.flatMap { listOf(it.account, it.debit.toString(), it.amount) } }, { l -> l.chunked(3).map { Side(it[0], it[1].toBoolean(), it[2]) } },
)

@Composable
fun NewVoucherScreen(onBack: () -> Unit) {
    val app = LocalApp.current
    val lang = language()
    val action = rememberAction()
    val state by rememberLoad(lang) { read { accounts(lang) } }
    var id by rememberSaveable { mutableStateOf("") }
    var kind by rememberSaveable { mutableStateOf(VoucherKind.CONTRA) }
    var date by rememberSaveable { mutableStateOf<String?>(null) }
    var from by rememberSaveable { mutableStateOf("") }
    var to by rememberSaveable { mutableStateOf("") }
    var amount by rememberSaveable { mutableStateOf("") }
    var notes by rememberSaveable { mutableStateOf("") }
    var sides by rememberSaveable(stateSaver = SidesSaver) { mutableStateOf(listOf(Side("", true, ""), Side("", false, ""))) }
    ClearErrorOn(action, kind, date, from, to, amount, notes, sides)
    val all = (state as? Load.Ready)?.value.orEmpty().filter { !it.protected }
    fun choices(rows: List<AccountRow>) = rows.map { Choice(it.id, it.name, it.name) }
    val money = choices(all.filter { it.money })
    FormScreen(stringResource(R.string.new_entry), onBack, bottom = {
        BottomArea {
            ErrorBox(action.error)
            MainButton(stringResource(R.string.save), action) {
                action.run {
                    if (id.isEmpty()) id = app.read { newId() }
                    val lines = if (kind == VoucherKind.CONTRA) number(amount, 2, "amount").let { listOf(VoucherLine(to, it), VoucherLine(from, -it)) }
                    else sides.filter { it.account.isNotEmpty() || it.amount.isNotBlank() }.map { s ->
                        VoucherLine(s.account, number(s.amount, 2, "amount").let { if (s.debit) it else -it })
                    }
                    app.write { saveVoucher(VoucherInput(id, kind, date, lines, notes)) }
                    onBack()
                }
            }
        }
    }) {
        Chips(
            listOf(
                VoucherKind.CONTRA.name to stringResource(R.string.move_money), VoucherKind.JOURNAL.name to stringResource(R.string.journal_entry),
                VoucherKind.OPENING.name to stringResource(R.string.opening_entry),
            ), kind.name,
        ) { kind = VoucherKind.valueOf(it) }
        Muted(stringResource(when (kind) {
            VoucherKind.CONTRA -> R.string.move_money_help
            VoucherKind.JOURNAL -> R.string.journal_entry_help
            VoucherKind.OPENING -> R.string.opening_entry_help
        }))
        DateField(stringResource(R.string.date), date, stringResource(R.string.empty_is_today), canClear = true) { date = it }
        if (kind == VoucherKind.CONTRA) {
            PickField(stringResource(R.string.from), money, from) { from = it }
            PickField(stringResource(R.string.to), money, to) { to = it }
            MoneyField(amount, { amount = it }, stringResource(R.string.amount))
        } else {
            sides.forEachIndexed { i, s ->
                fun put(new: Side) { sides = sides.toMutableList().also { it[i] = new } }
                Panel {
                    Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        PickField(stringResource(R.string.account), choices(all), s.account) { put(s.copy(account = it)) }
                        Chips(listOf("d" to stringResource(R.string.debit_long), "c" to stringResource(R.string.credit_long)), if (s.debit) "d" else "c") { put(s.copy(debit = it == "d")) }
                        MoneyField(s.amount, { put(s.copy(amount = it)) }, stringResource(R.string.amount))
                    }
                }
            }
            TextButton({ sides = sides + Side("", false, "") }) { Text(stringResource(R.string.add_line)) }
            val sum = { debit: Boolean -> sides.filter { it.debit == debit }.sumOf { parseNumber(it.amount, 2u) ?: 0 } }
            AmountRow(stringResource(R.string.debit_long), rupees(sum(true)))
            AmountRow(stringResource(R.string.credit_long), rupees(sum(false)))
        }
        Field(notes, { notes = it }, stringResource(R.string.notes), caps = KeyboardCapitalization.Sentences)
        Muted(stringResource(R.string.ask_accountant))
    }
}

@Composable
fun YearsScreen(onBack: () -> Unit) {
    val app = LocalApp.current
    val state by rememberLoad { read { lockedUntil() to years() } }
    var locking by remember { mutableStateOf(false) }
    var closing by remember { mutableStateOf<YearRow?>(null) }
    var opening by remember { mutableStateOf<YearRow?>(null) }
    val lock = (state as? Load.Ready)?.value?.first
    FormScreen(stringResource(R.string.years), onBack) {
        Loaded(state) { (until, years) ->
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Section(stringResource(R.string.locked_period))
                Text(if (until == null) stringResource(R.string.nothing_locked) else stringResource(R.string.locked_until, day(until)))
                Muted(stringResource(R.string.locked_help))
                SecondButton(stringResource(R.string.change)) { locking = true }
                Section(stringResource(R.string.close_year))
                Muted(stringResource(R.string.close_year_help))
                for (y in years) Panel {
                    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        Text(y.fy, style = MaterialTheme.typography.titleSmall)
                        Muted(day(y.firstDay) + " – " + day(y.lastDay))
                        if (y.closed) {
                            StatusChip(stringResource(R.string.year_closed), Tone.Good)
                            TextButton({ opening = y }) { Text(stringResource(R.string.open_year_again)) }
                        } else if (y.canClose) SecondButton(stringResource(R.string.close_year)) { closing = y }
                        else StatusChip(stringResource(R.string.year_running), Tone.Plain)
                    }
                }
                Muted(stringResource(R.string.ask_accountant))
            }
        }
    }
    if (locking) {
        var date by rememberSaveable { mutableStateOf(lock) }
        var reason by rememberSaveable { mutableStateOf("") }
        Ask(stringResource(R.string.locked_period), stringResource(R.string.save), { locking = false }, date + reason, onYes = { app.write { setLock(date, reason) } }) {
            DateField(stringResource(R.string.locked_to), date, canClear = true) { date = it }
            if (lock != null) Field(reason, { reason = it }, stringResource(R.string.reason), caps = KeyboardCapitalization.Sentences, help = stringResource(R.string.unlock_reason_help))
        }
    }
    closing?.let { y ->
        Ask(stringResource(R.string.close_year) + " " + y.fy, stringResource(R.string.close_year), { closing = null }, onYes = { app.write { closeYear(y.fy) } }) {
            Text(stringResource(R.string.close_year_text))
        }
    }
    opening?.let { y ->
        AskReason(stringResource(R.string.open_year_again), stringResource(R.string.open_year_text), { opening = null }) { app.write { reopenYear(y.fy, it) } }
    }
}
