package app.businessos.ui

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import app.businessos.R
import uniffi.bos_core.NoteInput
import uniffi.bos_core.NoteKind
import uniffi.bos_core.NoteLine
import uniffi.bos_core.ReturnableLine

/** Goods coming back, or a price that is corrected after the bill. */
@Composable
fun NoteScreen(billId: String, onBack: () -> Unit, open: (String) -> Unit) {
    val state by rememberLoad(billId) { read { bill(billId, false) to returnable(billId) } }
    val title = stringResource(R.string.return_goods)
    when (val s = state) {
        is Load.Ready -> NoteForm(
            title, billId, s.value.first.row.number, s.value.second, s.value.first.charges.isNotEmpty(),
            s.value.first.partyId != null, onBack, open,
        )
        else -> FormScreen(title, onBack) { Loaded(s) {} }
    }
}

@Composable
private fun NoteForm(
    title: String, billId: String, number: String, lines: List<ReturnableLine>, hasCharges: Boolean, hasParty: Boolean,
    onBack: () -> Unit, open: (String) -> Unit,
) {
    val app = LocalApp.current
    val action = rememberAction()
    var id by rememberSaveable { mutableStateOf("") }
    var kind by rememberSaveable { mutableStateOf(NoteKind.RETURN) }
    var typed by rememberSaveable { mutableStateOf(List(lines.size) { "" }) }
    var restock by rememberSaveable { mutableStateOf(true) }
    var charges by rememberSaveable { mutableStateOf(false) }
    var reason by rememberSaveable { mutableStateOf("") }
    // Without an account the money can only be given back.
    var back by rememberSaveable { mutableStateOf(!hasParty) }
    val pay = rememberPay(0)

    fun note(noteId: String) = NoteInput(
        id = noteId, kind = kind, billId = billId, withCharges = charges && kind == NoteKind.RETURN, reason = reason, refund = null,
        lines = lines.mapIndexedNotNull { i, l ->
            if (typed[i].isBlank()) null
            else if (kind == NoteKind.RETURN) {
                val qty = number(typed[i], 3, "quantity")
                NoteLine(l.itemId, qty, if (qty == l.qtyLeftE3) l.freeLeftE3 else 0, 0, restock)
            } else NoteLine(l.itemId, l.qtyLeftE3, 0, number(typed[i], 4, "price"), false)
        },
    )
    val preview by rememberLoad(typed, kind, charges, restock) {
        if (typed.all { it.isBlank() }) null else read { previewNote(note("preview")) }
    }
    ClearErrorOn(action, typed, kind, reason, pay.value.copy(id = ""))
    val result = (preview as? Load.Ready)?.value
    val refundable = if (result == null || kind == NoteKind.PRICE_RISE) 0 else result.totals.payable - result.againstBill
    FormScreen(title, onBack, bottom = {
        BottomArea {
            ErrorBox(action.error)
            MainButton(
                if (result == null) stringResource(R.string.save) else stringResource(R.string.save_of, rupees(result.totals.payable)),
                action, enabled = result != null && reason.isNotBlank(),
            ) {
                action.run {
                    if (id.isEmpty()) id = app.read { newId() }
                    val refund = if (refundable > 0 && back) app.input(pay).copy(amountPaise = refundable) else null
                    val done = app.write { saveNote(note(id).copy(refund = refund)) }
                    onBack()
                    open("bill/${done.row.id}")
                }
            }
        }
    }) {
        Muted(stringResource(R.string.for_bill, number))
        Chips(
            listOf(
                NoteKind.RETURN.name to stringResource(R.string.note_return), NoteKind.PRICE_CUT.name to stringResource(R.string.note_cut),
                NoteKind.PRICE_RISE.name to stringResource(R.string.note_rise),
            ), kind.name,
        ) {
            kind = NoteKind.valueOf(it)
            typed = List(lines.size) { "" }
        }
        lines.forEachIndexed { i, l ->
            if (l.qtyLeftE3 <= 0) return@forEachIndexed
            Panel {
                Column(Modifier.padding(16.dp)) {
                    Text(l.name, style = MaterialTheme.typography.titleSmall)
                    Muted(stringResource(R.string.on_bill_left, quantity(l.qtyLeftE3, l.unit), price(l.unitPriceE4)))
                    val set: (String) -> Unit = { v -> typed = typed.toMutableList().also { it[i] = v } }
                    if (kind == NoteKind.RETURN) Field(
                        typed[i], set, stringResource(R.string.quantity_back), type = KeyboardType.Decimal, suffix = l.unit,
                    ) else MoneyField(typed[i], set, stringResource(if (kind == NoteKind.PRICE_CUT) R.string.less_per_piece else R.string.more_per_piece))
                }
            }
        }
        if (kind == NoteKind.RETURN) {
            SwitchRow(stringResource(R.string.back_to_stock), restock, stringResource(R.string.back_to_stock_help)) { restock = it }
            if (hasCharges) SwitchRow(stringResource(R.string.charges_back), charges) { charges = it }
        }
        Field(reason, { reason = it }, stringResource(R.string.reason), caps = KeyboardCapitalization.Sentences)
        Loaded(preview) { p ->
            if (p != null) Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                TotalsRows(p.totals)
                if (kind != NoteKind.PRICE_RISE && p.againstBill > 0) AmountRow(stringResource(R.string.lowers_due), rupees(p.againstBill))
            }
        }
        if (refundable > 0) {
            Text(stringResource(R.string.for_customer, rupees(refundable)))
            if (hasParty) Chips(
                listOf("advance" to stringResource(R.string.keep_as_advance), "back" to stringResource(R.string.give_back)),
                if (back) "back" else "advance",
            ) { back = it == "back" }
            if (back) PayFields(pay, null)
        }
        Muted(stringResource(R.string.ask_accountant))
    }
}
