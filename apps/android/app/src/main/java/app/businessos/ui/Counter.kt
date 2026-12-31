package app.businessos.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import app.businessos.R
import app.businessos.Reasons
import app.businessos.device.openDrawer
import android.text.format.DateFormat
import java.util.Date
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.bos_core.BillPreview
import uniffi.bos_core.DocType
import uniffi.bos_core.PaymentInput
import uniffi.bos_core.ShiftRow
import uniffi.bos_core.parseNumber

/** Fast selling at the counter: scan or tap, take the money, next customer. It uses the same bill as everywhere. */
@Composable
fun CounterScreen(onBack: () -> Unit, open: (String) -> Unit) {
    val app = LocalApp.current
    val cart = app.cart
    val action = rememberAction()
    val focus = remember { FocusRequester() }
    var typed by rememberSaveable { mutableStateOf("") }
    var scanning by remember { mutableStateOf(false) }
    var taking by rememberSaveable { mutableStateOf(false) }
    var done by remember { mutableStateOf<Sold?>(null) }
    var unknown by remember { mutableStateOf("") }
    val shift by rememberLoad { read { openShift() } }
    val lines = cart.lines.toList()
    val preview by rememberLoad(lines, cart.party, cart.head) {
        val bill = cart.toBill()
        if (lines.isEmpty()) null else read { previewBill(bill) }
    }
    val found by rememberLoad(typed) { if (typed.isBlank()) listOf() else read { products(typed, null, 12u) } }
    LaunchedEffect(Unit) {
        // A quotation in work is held; the counter always makes a bill.
        if (cart.head.docType != DocType.TAX_INVOICE) cart.start(DocType.TAX_INVOICE)
    }
    fun enter(code: String) = action.run {
        unknown = ""
        val first = (found as? Load.Ready)?.value?.singleOrNull()
        when {
            code.isBlank() -> {}
            cart.scan(code.trim()) -> typed = ""
            first != null -> {
                cart.add(first)
                typed = ""
            }
            else -> unknown = code
        }
        focus.requestFocus()
    }
    val p = (preview as? Load.Ready)?.value
    Screen(stringResource(R.string.counter), onBack, actions = {
        TextButton({ open("shifts") }) { Text(stringResource(if ((shift as? Load.Ready)?.value == null) R.string.start_shift else R.string.shift)) }
        if (lines.isNotEmpty()) TextButton({ action.run { cart.start(DocType.TAX_INVOICE) } }) { Text(stringResource(R.string.hold)) }
    }, bottom = {
        BottomArea {
            ErrorBox(action.error)
            if (preview is Load.Failed) ErrorBox((preview as Load.Failed).error)
            if (p != null && p.prescriptionFor.isNotEmpty() && cart.head.prescription == null) {
                PrescriptionPanel(null, p.prescriptionFor) { rx -> action.run { cart.change { it.copy(prescription = rx) } } }
            }
            AmountRow(pluralStringResource(R.plurals.items, lines.size, lines.size), rupees(p?.totals?.payable ?: 0), strong = true)
            Button({ taking = true }, Modifier.fillMaxWidth().heightIn(min = 64.dp), enabled = p != null && !action.busy) {
                Text(stringResource(R.string.take_money), style = MaterialTheme.typography.titleLarge)
            }
        }
    }) { pad ->
        Column(Modifier.padding(pad)) {
            OutlinedTextField(
                typed, { typed = it }, Modifier.fillMaxWidth().padding(horizontal = 16.dp).focusRequester(focus),
                label = { Text(stringResource(R.string.scan_or_type)) }, singleLine = true,
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done), keyboardActions = KeyboardActions(onDone = { enter(typed) }),
                trailingIcon = { IconButton({ scanning = true }) { Icon(painterResource(R.drawable.ic_scan), stringResource(R.string.scan_barcode)) } },
            )
            if (unknown.isNotEmpty()) Text(stringResource(R.string.unknown_code, unknown), Modifier.padding(16.dp), MaterialTheme.colorScheme.error)
            LazyColumn(contentPadding = PaddingValues(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                val hits = (found as? Load.Ready)?.value.orEmpty()
                if (typed.isNotBlank()) items(hits, key = { "f" + it.id }) { h ->
                    Panel(onClick = {
                        action.run {
                            cart.add(h)
                            typed = ""
                        }
                    }) { Column(Modifier.padding(16.dp)) { AmountRow(h.name, rupees(h.sellingPriceE4 / 100)) } }
                }
                if (typed.isBlank() && lines.isEmpty()) item { EmptyBox(R.drawable.ic_scan, stringResource(R.string.bill_no_items), stringResource(R.string.counter_empty)) }
                // The newest line is on top, where the eye is after scanning.
                if (typed.isBlank()) items(lines.indices.reversed().toList(), key = { "$it ${lines[it].product.id}" }) { i ->
                    val l = lines[i]
                    Panel {
                        Row(Modifier.padding(start = 16.dp), verticalAlignment = Alignment.CenterVertically) {
                            Column(Modifier.weight(1f).padding(vertical = 8.dp)) {
                                Text(l.product.name)
                                Muted("${quantity(l.qty, l.unit)} × ${price(l.price)}" + (p?.lineTotals?.getOrNull(i)?.let { " = " + rupees(it) } ?: ""))
                            }
                            val less = stringResource(R.string.one_less, l.product.name)
                            val more = stringResource(R.string.one_more, l.product.name)
                            IconButton({ action.run { cart.change(i, l.copy(qty = l.qty - 1000)) } }, Modifier.size(56.dp).semantics { contentDescription = less }) {
                                Text("−", style = MaterialTheme.typography.headlineSmall)
                            }
                            IconButton({ action.run { cart.change(i, l.copy(qty = l.qty + 1000)) } }, Modifier.size(56.dp).semantics { contentDescription = more }) {
                                Text("+", style = MaterialTheme.typography.headlineSmall)
                            }
                        }
                    }
                }
                if (typed.isBlank() && lines.isNotEmpty()) item {
                    TextButton({ open("newbill") }) { Text(stringResource(R.string.open_full_bill)) }
                }
            }
        }
    }
    if (scanning) Scanner({ scanning = false }) { enter(it) }
    if (taking && p != null) TakeMoney(p, action, { taking = false }) { sold ->
        taking = false
        done = sold
    }
    done?.let { s -> SoldDialog(s, open) { done = null } }
}

private class Sold(val id: String, val number: String, val change: Long)

/** Whole notes that a customer may hand over for this amount. */
fun quickCash(payable: Long): List<Long> =
    listOf(1_000L, 5_000, 10_000, 20_000, 50_000, 200_000).map { note -> (payable + note - 1) / note * note }.filter { it > payable }.distinct().sorted().take(4)

/** [action] belongs to the page: this window closes as soon as the bill is empty, and the sale must still finish. */
@Composable
private fun TakeMoney(p: BillPreview, action: Action, onClose: () -> Unit, onSold: (Sold) -> Unit) {
    val app = LocalApp.current
    val payable = p.totals.payable
    var method by rememberSaveable { mutableStateOf(Method.Cash) }
    var given by rememberSaveable { mutableStateOf(plain(payable, 2)) }
    var asking by remember { mutableStateOf(false) }
    val cash = parseNumber(given, 2u) ?: 0
    val change = if (method == Method.Cash) (cash - payable).coerceAtLeast(0) else 0
    fun sell(reasons: Reasons) = action.run {
        val pay = PaymentInput(app.read { newId() }, method.code, payable, "")
        val id = app.cart.sell(if (payable > 0) listOf(pay) else listOf(), 0, reasons)
        onSold(Sold(id, app.read { bill(id, "en") }.row.number, change))
    }
    if (asking) return UnusualSale(p, payable, { asking = false }) { sell(it) }
    AlertDialog(
        onDismissRequest = onClose,
        title = { Text(stringResource(R.string.take_money) + " · " + rupees(payable)) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), Arrangement.spacedBy(8.dp)) {
                MethodChips(method) { method = it ?: method }
                if (method == Method.Cash) {
                    MoneyField(given, { given = it }, stringResource(R.string.cash_given))
                    Chips((listOf(payable) + quickCash(payable)).map { it.toString() to if (it == payable) stringResource(R.string.exact) else rupees(it) }, cash.toString()) { given = plain(it.toLong(), 2) }
                    AmountRow(stringResource(R.string.give_change), rupees(change), strong = true)
                }
                ErrorBox(action.error)
            }
        },
        confirmButton = {
            Button({ if (p.unusual(payable)) asking = true else sell(Reasons()) }, enabled = !action.busy && (method != Method.Cash || cash >= payable)) {
                Text(stringResource(R.string.save_bill))
            }
        },
        dismissButton = { TextButton(onClose) { Text(stringResource(R.string.back)) } },
    )
}

@Composable
private fun SoldDialog(s: Sold, open: (String) -> Unit, onClose: () -> Unit) {
    val app = LocalApp.current
    val context = LocalContext.current
    val action = rememberAction()
    val printer by rememberLoad { read { setting("printer").orEmpty() } }
    val address = (printer as? Load.Ready)?.value.orEmpty()
    AlertDialog(
        onDismissRequest = onClose,
        title = { Text(stringResource(R.string.bill_saved)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Muted(s.number)
                if (s.change > 0) AmountRow(stringResource(R.string.give_change), rupees(s.change), strong = true)
                if (address.isNotEmpty()) {
                    SecondButton(stringResource(R.string.print), Modifier.fillMaxWidth(), !action.busy) { action.run { app.sendToPrinter(context, address) { app.billFile(context, s.id, it) } } }
                    SecondButton(stringResource(R.string.open_drawer), Modifier.fillMaxWidth(), !action.busy) { action.run { withContext(Dispatchers.IO) { openDrawer(context, address) } } }
                }
                TextButton({
                    onClose()
                    open("bill/${s.id}")
                }) { Text(stringResource(R.string.see_bill)) }
                ErrorBox(action.error)
            }
        },
        confirmButton = { Button(onClose) { Text(stringResource(R.string.next_bill)) } },
    )
}

@Composable
fun ShiftsScreen(onBack: () -> Unit) {
    val app = LocalApp.current
    val context = LocalContext.current
    val state by rememberLoad { read { openShift() to shifts(60u) } }
    var closing by remember { mutableStateOf(false) }
    var starting by remember { mutableStateOf(false) }
    val now = (state as? Load.Ready)?.value?.first
    fun at(ms: Long) = Date(ms).let { DateFormat.getDateFormat(context).format(it) + " " + DateFormat.getTimeFormat(context).format(it) }
    Screen(stringResource(R.string.shifts), onBack) { pad ->
        LazyColumn(Modifier.padding(pad)) {
            item {
                Loaded(state) {
                    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                        Muted(stringResource(R.string.shift_help))
                        if (now == null) Button({ starting = true }, Modifier.fillMaxWidth().heightIn(min = 52.dp)) { Text(stringResource(R.string.start_shift)) }
                        else {
                            AmountRow(stringResource(R.string.shift_since), at(now.openedMs))
                            AmountRow(stringResource(R.string.cash_at_start), rupees(now.openingPaise))
                            AmountRow(stringResource(R.string.cash_should_be), rupees(now.expectedPaise), strong = true)
                            Button({ closing = true }, Modifier.fillMaxWidth().heightIn(min = 52.dp)) { Text(stringResource(R.string.close_shift)) }
                        }
                    }
                }
            }
            items((state as? Load.Ready)?.value?.second.orEmpty().filter { it.closedMs != null }, key = { it.id }) { s ->
                val counted = s.countedPaise ?: 0
                ListRow(at(s.openedMs), listOf(s.closedMs?.let(::at).orEmpty(), s.notes).filter { it.isNotEmpty() }.joinToString("\n"), {}) {
                    Text(rupees(counted))
                    when {
                        counted == s.expectedPaise -> StatusChip(stringResource(R.string.cash_right), Tone.Good)
                        counted < s.expectedPaise -> StatusChip(stringResource(R.string.cash_missing, rupees(s.expectedPaise - counted)), Tone.Bad)
                        else -> StatusChip(stringResource(R.string.cash_extra, rupees(counted - s.expectedPaise)), Tone.Warn)
                    }
                }
            }
        }
    }
    if (starting) {
        var cash by rememberSaveable { mutableStateOf("") }
        Ask(stringResource(R.string.start_shift), stringResource(R.string.start), { starting = false }, cash, onYes = {
            val paise = number(cash, 2, "amount")
            app.write { startShift(newId(), paise) }
        }) { MoneyField(cash, { cash = it }, stringResource(R.string.cash_in_drawer)) }
    }
    if (closing && now != null) CloseShift(now) { closing = false }
}

private val NOTES = listOf(500L, 200, 100, 50, 20, 10, 5, 2, 1)

@Composable
private fun CloseShift(s: ShiftRow, onClose: () -> Unit) {
    val app = LocalApp.current
    var counts by rememberSaveable { mutableStateOf(List(NOTES.size) { "" }) }
    var cash by rememberSaveable { mutableStateOf("") }
    var notes by rememberSaveable { mutableStateOf("") }
    Ask(stringResource(R.string.close_shift), stringResource(R.string.close_shift), onClose, cash, cash.isNotBlank(), stringResource(R.string.back), onYes = {
        val paise = number(cash, 2, "amount")
        app.write { closeShift(paise, notes) }
    }) {
        Muted(stringResource(R.string.count_cash_help))
        for (pair in NOTES.indices.chunked(3)) Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            for (i in pair) Field(counts[i], { v ->
                counts = counts.toMutableList().also { it[i] = v.filter(Char::isDigit).take(5) }
                cash = plain(NOTES.indices.sumOf { (counts[it].toLongOrNull() ?: 0) * NOTES[it] * 100 }, 2).ifEmpty { "0" }
            }, "₹${NOTES[i]} ×", Modifier.weight(1f), KeyboardType.Number)
        }
        MoneyField(cash, { cash = it }, stringResource(R.string.counted_cash))
        AmountRow(stringResource(R.string.cash_should_be), rupees(s.expectedPaise))
        Field(notes, { notes = it }, stringResource(R.string.notes), caps = KeyboardCapitalization.Sentences)
    }
}
