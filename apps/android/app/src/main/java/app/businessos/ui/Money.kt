package app.businessos.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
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
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import app.businessos.R
import app.businessos.device.receipt
import app.businessos.device.shareFile
import uniffi.bos_core.BillShare
import uniffi.bos_core.ExpenseInput
import uniffi.bos_core.ExpenseRow
import uniffi.bos_core.Party
import uniffi.bos_core.PaymentListRow
import uniffi.bos_core.Receipt
import uniffi.bos_core.Side

@Composable
fun PaymentsScreen(onBack: () -> Unit, open: (String) -> Unit) {
    val paged = rememberPaged<PaymentListRow> { last -> read { payments(null, last?.id, PAGE.toUInt()) } }
    Screen(stringResource(R.string.payments), onBack) { pad ->
        LazyColumn(Modifier.padding(pad)) {
            pagedRows(paged, empty = {
                EmptyBox(R.drawable.ic_bill, stringResource(R.string.nothing_here), stringResource(R.string.no_payments_text))
            }) { PaymentRow(it) { open("payment/${it.id}") } }
        }
    }
}

@Composable
fun PaymentRow(p: PaymentListRow, onClick: () -> Unit) =
    ListRow(p.partyName.ifEmpty { stringResource(R.string.walk_in) }, listOf(p.number, "${day(p.date)} · ${methodName(p.method)}").filter { it.isNotEmpty() }.joinToString("\n"), onClick) {
        Text((if (p.incoming) "" else "− ") + rupees(p.amountPaise))
        when {
            p.cancelled -> StatusChip(stringResource(R.string.cancelled), Tone.Plain)
            p.incoming == (p.side == Side.SUPPLIER) -> StatusChip(stringResource(if (p.incoming) R.string.came_back else R.string.given_back), Tone.Plain)
            p.usedPaise < p.amountPaise -> StatusChip(stringResource(R.string.advance_chip, rupees(p.amountPaise - p.usedPaise)), Tone.Warn)
        }
    }

@Composable
fun PaymentScreen(id: String, onBack: () -> Unit, open: (String) -> Unit) {
    val app = LocalApp.current
    val context = LocalContext.current
    val action = rememberAction()
    val state by rememberLoad(id) { read { payment(id) to setting("printer").orEmpty() } }
    var cancelling by remember { mutableStateOf(false) }
    FormScreen((state as? Load.Ready)?.value?.first?.number.orEmpty().ifEmpty { stringResource(R.string.payments) }, onBack) {
        Loaded(state) { (p, printer) ->
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Panel {
                    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        Text(p.partyName.ifEmpty { stringResource(R.string.walk_in) }, style = MaterialTheme.typography.titleMedium)
                        Muted(day(p.date) + " · " + methodName(p.method))
                        AmountRow(stringResource(if (p.side == Side.SUPPLIER) (if (p.incoming) R.string.came_back else R.string.paid) else if (p.incoming) R.string.received else R.string.given_back), rupees(p.amountPaise), strong = true)
                        AmountRow(stringResource(R.string.used_for_bills), rupees(p.usedPaise))
                        for (t in listOf(p.reference, p.notes)) if (t.isNotEmpty()) Muted(t)
                        if (p.cancelled) {
                            StatusChip(stringResource(R.string.cancelled), Tone.Plain)
                            Muted(stringResource(R.string.reason) + ": " + p.cancelReason)
                        }
                    }
                }
                ErrorBox(action.error)
                MainButton(stringResource(R.string.share_receipt), action) {
                    action.run { shareFile(context, app.receiptFile(context, id), p.number) }
                }
                SecondButton(stringResource(R.string.print_receipt), Modifier.fillMaxWidth(), !action.busy) {
                    if (printer.isEmpty()) open("printer")
                    else action.run { app.sendToPrinter(context, printer) { app.receiptFile(context, id, it) } }
                }
                if (!p.cancelled) TextButton({ cancelling = true }) { Text(stringResource(R.string.cancel_payment)) }
            }
        }
    }
    if (cancelling) AskReason(stringResource(R.string.cancel_payment), stringResource(R.string.cancel_payment_text), { cancelling = false }) {
        app.write { cancelPayment(id, it) }
    }
}

/** Money from a customer: for the oldest bills, for chosen bills, or as an advance. */
@Composable
fun ReceiveScreen(side: Side, partyId: String, onBack: () -> Unit) {
    val buying = side == Side.SUPPLIER
    val state by rememberLoad(partyId) { read { party(partyId) to unpaidBills(side, partyId) } }
    val ready = (state as? Load.Ready)?.value
    val title = stringResource(if (buying) R.string.pay_supplier else R.string.receive_payment)
    if (ready == null) return FormScreen(title, onBack) { Loaded(state) {} }
    val (party, bills) = ready
    val app = LocalApp.current
    val action = rememberAction()
    val owed = if (buying) party.payablePaise else party.duePaise
    val pay = rememberPay(owed)
    var notes by rememberSaveable { mutableStateOf("") }
    var how by rememberSaveable { mutableStateOf(if (bills.isEmpty()) "advance" else "oldest") }
    var chosen by rememberSaveable { mutableStateOf(mapOf<String, String>()) }
    ClearErrorOn(action, pay.value.copy(id = ""), how, chosen)
    FormScreen(title, onBack, bottom = {
        BottomArea {
            ErrorBox(action.error)
            MainButton(stringResource(R.string.save), action) {
                action.run {
                    val shares = if (how != "choose") emptyList() else chosen.filter { it.value.isNotBlank() }
                        .map { BillShare(it.key, number(it.value, 2, "amount")) }
                    val receipt = Receipt(side, app.input(pay), partyId, notes, shares, how == "oldest")
                    app.write { receivePayment(receipt) }
                    onBack()
                }
            }
        }
    }) {
        Text(party.name, style = MaterialTheme.typography.titleMedium)
        AmountRow(stringResource(if (buying) R.string.to_pay else R.string.to_receive), rupees(owed))
        PayFields(pay)
        Section(stringResource(R.string.use_it_for))
        Chips(
            listOf(
                "oldest" to stringResource(R.string.oldest_first), "choose" to stringResource(R.string.choose_bills),
                "advance" to stringResource(R.string.only_advance),
            ), how,
        ) { how = it }
        Muted(stringResource(R.string.rest_is_advance))
        if (how == "choose") for (b in bills) MoneyField(
            chosen[b.id].orEmpty(), { chosen = chosen + (b.id to it) }, b.refNumber.ifEmpty { b.number } + " · " + stringResource(R.string.part_paid, rupees(b.due)),
        )
        Field(notes, { notes = it }, stringResource(R.string.notes), caps = KeyboardCapitalization.Sentences)
    }
}

@Composable
fun RefundDialog(party: Party, side: Side = Side.CUSTOMER, onClose: () -> Unit) {
    val ahead = if (side == Side.SUPPLIER) party.paidAheadPaise else party.advancePaise
    val app = LocalApp.current
    val pay = rememberPay(ahead)
    Ask(stringResource(if (side == Side.SUPPLIER) R.string.money_came_back else R.string.refund_advance), stringResource(R.string.save), onClose, pay.value.copy(id = ""), onYes = {
        val p = app.input(pay)
        app.write { refund(side, party.id, p, "") }
    }) {
        Text(stringResource(R.string.advance_left, rupees(ahead)))
        PayFields(pay)
    }
}

/** Heads that come with the app are translated; heads of the owner keep their name. */
@Composable
private fun headName(code: String, name: String) = word("account-$code").takeIf { it != "account-$code" } ?: name

@Composable
fun ExpensesScreen(onBack: () -> Unit, open: (String) -> Unit) {
    val app = LocalApp.current
    val paged = rememberPaged<ExpenseRow> { last -> read { expenses(last?.id, PAGE.toUInt()) } }
    var cancelling by remember { mutableStateOf<ExpenseRow?>(null) }
    Screen(stringResource(R.string.expenses), onBack, bottom = {
        BottomArea { SecondButton(stringResource(R.string.add_expense), Modifier.fillMaxWidth()) { open("expense") } }
    }) { pad ->
        LazyColumn(Modifier.padding(pad)) {
            pagedRows(paged, empty = {
                EmptyBox(R.drawable.ic_bill, stringResource(R.string.nothing_here), stringResource(R.string.no_expenses_text))
            }) { e ->
                val more = listOf(day(e.date), methodName(e.method), e.paidTo, e.notes, e.cancelReason).filter { it.isNotEmpty() }
                ListRow(headName(e.headCode, e.headName), more.joinToString(" · "), { if (!e.cancelled) cancelling = e }) {
                    Text(rupees(e.amountPaise))
                    if (e.cancelled) StatusChip(stringResource(R.string.cancelled), Tone.Plain)
                }
            }
        }
    }
    cancelling?.let { e ->
        AskReason(stringResource(R.string.cancel_expense), headName(e.headCode, e.headName) + " · " + rupees(e.amountPaise), { cancelling = null }) {
            app.write { cancelExpense(e.id, it) }
        }
    }
}

@Composable
fun ExpenseForm(onBack: () -> Unit) {
    val app = LocalApp.current
    val action = rememberAction()
    val state by rememberLoad { read { expenseHeads() to today() } }
    val ready = (state as? Load.Ready)?.value
    val title = stringResource(R.string.add_expense)
    if (ready == null) return FormScreen(title, onBack) { Loaded(state) {} }
    val pay = rememberPay(0)
    var head by rememberSaveable { mutableStateOf("") }
    var date by rememberSaveable { mutableStateOf(ready.second) }
    var paidTo by rememberSaveable { mutableStateOf("") }
    var notes by rememberSaveable { mutableStateOf("") }
    var adding by remember { mutableStateOf(false) }
    ClearErrorOn(action, pay.value.copy(id = ""), head, date)
    FormScreen(title, onBack, bottom = {
        BottomArea {
            ErrorBox(action.error)
            MainButton(stringResource(R.string.save), action) {
                action.run {
                    val e = ExpenseInput(app.input(pay), head, date, paidTo, notes)
                    app.write { saveExpense(e) }
                    onBack()
                }
            }
        }
    }) {
        Section(stringResource(R.string.expense_head))
        Chips(ready.first.map { it.code to headName(it.code, it.name) }, head) { head = it }
        TextButton({ adding = true }) { Text(stringResource(R.string.new_expense_head)) }
        PayFields(pay)
        DateField(stringResource(R.string.date), date) { date = it ?: date }
        Field(paidTo, { paidTo = it }, stringResource(R.string.paid_to_optional))
        Field(notes, { notes = it }, stringResource(R.string.notes), caps = KeyboardCapitalization.Sentences)
        Muted(stringResource(R.string.expense_help))
    }
    if (adding) {
        var name by rememberSaveable { mutableStateOf("") }
        Ask(stringResource(R.string.new_expense_head), stringResource(R.string.save), { adding = false }, name, name.isNotBlank(), onYes = {
            head = app.write { addExpenseHead(name) }
        }) { Field(name, { name = it }, stringResource(R.string.name)) }
    }
}
