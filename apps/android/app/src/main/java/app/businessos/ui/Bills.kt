package app.businessos.ui

import androidx.annotation.StringRes
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.HorizontalDivider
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
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import app.businessos.AppState
import app.businessos.R
import app.businessos.device.pdfPages
import app.businessos.device.shareBill
import app.businessos.device.writeBillFile
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.bos_core.BillDetail
import uniffi.bos_core.BillRow
import uniffi.bos_core.BillStatus
import uniffi.bos_core.Payment
import uniffi.bos_core.Totals
import uniffi.bos_core.formatPercent
import java.io.File

/** Payment methods in the order shown, with the codes that the core knows. */
enum class Method(val code: String, @StringRes val label: Int) {
    Cash("cash", R.string.cash),
    Upi("upi", R.string.upi),
    Card("card", R.string.card),
    Bank("bank", R.string.bank),
    Cheque("cheque", R.string.cheque),
}

@Composable
fun BillsScreen(open: (String) -> Unit) {
    val paged = rememberPaged<BillRow> { last -> read { bills(null, last?.id, PAGE.toUInt()) } }
    Screen(stringResource(R.string.tab_bills), null) { pad ->
        LazyColumn(Modifier.padding(pad), contentPadding = PaddingValues(bottom = 88.dp)) {
            pagedRows(paged, { it.id }, empty = {
                EmptyBox(
                    R.drawable.ic_bill, stringResource(R.string.no_bills), stringResource(R.string.no_bills_text),
                    stringResource(R.string.new_bill) to { open("newbill") },
                )
            }) { BillListRow(it) { open("bill/${it.id}") } }
        }
    }
}

@Composable
private fun buyer(row: BillRow) = row.buyerName.ifEmpty { stringResource(R.string.walk_in) }

@Composable
fun BillListRow(row: BillRow, onClick: () -> Unit) =
    ListRow(buyer(row), "${row.number}\n${row.date}", onClick) {
        Text(rupees(row.payable))
        BillStatusChip(row)
    }

@Composable
private fun BillStatusChip(row: BillRow) = when (row.status) {
    BillStatus.PAID -> StatusChip(stringResource(R.string.paid), Tone.Good)
    BillStatus.PARTLY_PAID -> StatusChip(stringResource(R.string.part_paid, rupees(row.due)), Tone.Warn)
    BillStatus.UNPAID -> StatusChip(stringResource(R.string.unpaid), Tone.Bad)
    BillStatus.CANCELLED -> StatusChip(stringResource(R.string.cancelled), Tone.Plain)
}

/** Makes the PDF in the language chosen in Settings and puts it in the share folder. */
private suspend fun AppState.billFile(context: android.content.Context, id: String, number: String): File {
    val pdf = read { billPdf(id, setting("bill_language") ?: "en") }
    return withContext(Dispatchers.IO) { writeBillFile(context, number, pdf) }
}

@Composable
fun BillScreen(id: String, isNew: Boolean, onBack: () -> Unit, open: (String) -> Unit) {
    val state by rememberLoad(id) { read { bill(id) } }
    val bill = (state as? Load.Ready)?.value
    Screen(bill?.row?.number.orEmpty(), onBack, bottom = {
        if (isNew) BottomArea {
            SecondButton(stringResource(R.string.next_bill), Modifier.fillMaxWidth()) {
                onBack()
                open("newbill")
            }
        }
    }) { pad ->
        LazyColumn(Modifier.padding(pad), contentPadding = PaddingValues(16.dp)) {
            item { Loaded(state) { BillContent(it, isNew, open) } }
        }
    }
}

@Composable
private fun BillContent(b: BillDetail, isNew: Boolean, open: (String) -> Unit) {
    val app = LocalApp.current
    val context = LocalContext.current
    val action = rememberAction()
    var paying by remember { mutableStateOf(false) }
    var cancelling by remember { mutableStateOf(false) }
    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
        if (isNew) Text(
            stringResource(R.string.bill_saved),
            Modifier.semantics { liveRegion = LiveRegionMode.Polite },
            MaterialTheme.colorScheme.primary, style = MaterialTheme.typography.titleLarge,
        )
        Panel {
            Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Text(buyer(b.row), style = MaterialTheme.typography.titleMedium)
                if (b.buyerPhone.isNotEmpty()) Muted(b.buyerPhone)
                Muted(stringResource(if (b.billOfSupply) R.string.bill_of_supply else R.string.tax_invoice) + " · " + b.row.date)
                AmountRow(stringResource(R.string.total), rupees(b.row.payable), strong = true)
                BillStatusChip(b.row)
                if (b.cancelReason.isNotEmpty()) Muted(stringResource(R.string.reason) + ": " + b.cancelReason)
            }
        }
        ErrorBox(action.error)
        MainButton(stringResource(R.string.share_bill), action) {
            action.run { shareBill(context, app.billFile(context, b.row.id, b.row.number), b.row.number) }
        }
        SecondButton(stringResource(R.string.see_bill), Modifier.fillMaxWidth()) { open("pdf/${b.row.id}") }
        if (b.row.due > 0) SecondButton(stringResource(R.string.take_payment), Modifier.fillMaxWidth()) { paying = true }
        Section(pluralStringResource(R.plurals.items, b.items.size, b.items.size))
        Panel {
            Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                for (i in b.items) Column {
                    AmountRow(i.name, rupees(i.total))
                    Muted(
                        "${quantity(i.qtyE3, i.unit)} × ${price(i.unitPriceE4)}" +
                            if (i.rateBp > 0) " · " + stringResource(R.string.gst_percent, formatPercent(i.rateBp)) else "",
                    )
                }
                HorizontalDivider()
                TotalsRows(b.totals)
            }
        }
        if (b.payments.isNotEmpty()) {
            Section(stringResource(R.string.payments))
            Panel {
                Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    for (p in b.payments) Column {
                        AmountRow(methodName(p.method), rupees(p.amount))
                        Muted(listOf(p.date, p.reference).filter { it.isNotEmpty() }.joinToString(" · "))
                    }
                }
            }
        }
        if (b.row.status != BillStatus.CANCELLED && b.payments.isEmpty()) {
            TextButton({ cancelling = true }) { Text(stringResource(R.string.cancel_bill)) }
        } else if (b.payments.isNotEmpty()) Muted(stringResource(R.string.cannot_cancel_paid))
    }
    if (paying) TakePayment(b.row) { paying = false }
    if (cancelling) CancelBill(b.row.id) { cancelling = false }
}

@Composable
private fun methodName(code: String) = Method.entries.find { it.code == code }?.let { stringResource(it.label) } ?: code

/** A unit price has up to four decimals; the last two are shown only when they are used. */
fun price(e4: Long): String = if (e4 % 100 == 0L) rupees(e4 / 100) else "₹\u00A0" + plain(e4, 4)

@Composable
fun TotalsRows(t: Totals) {
    if (t.discount > 0) AmountRow(stringResource(R.string.discount), "− " + rupees(t.discount))
    AmountRow(stringResource(R.string.taxable), rupees(t.taxable))
    if (t.cgst > 0) AmountRow(stringResource(R.string.cgst), rupees(t.cgst))
    if (t.sgst > 0) AmountRow(stringResource(R.string.sgst), rupees(t.sgst))
    if (t.igst > 0) AmountRow(stringResource(R.string.igst), rupees(t.igst))
    if (t.roundOff != 0L) AmountRow(stringResource(R.string.round_off), rupees(t.roundOff))
    AmountRow(stringResource(R.string.total), rupees(t.payable), strong = true)
}

@Composable
private fun TakePayment(row: BillRow, onClose: () -> Unit) {
    val app = LocalApp.current
    val action = rememberAction()
    var id by rememberSaveable { mutableStateOf("") }
    var amount by rememberSaveable { mutableStateOf(plain(row.due, 2)) }
    var method by rememberSaveable { mutableStateOf(Method.Cash) }
    var reference by rememberSaveable { mutableStateOf("") }
    AlertDialog(
        onDismissRequest = onClose,
        title = { Text(stringResource(R.string.take_payment)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(stringResource(R.string.still_to_pay, rupees(row.due)))
                MoneyField(amount, { amount = it }, stringResource(R.string.amount))
                MethodChips(method) { method = it ?: method }
                if (method != Method.Cash) Field(
                    reference, { reference = it }, stringResource(R.string.reference_optional),
                    caps = KeyboardCapitalization.None, help = stringResource(R.string.reference_help),
                )
                ErrorBox(action.error)
            }
        },
        confirmButton = {
            TextButton({
                action.run {
                    if (id.isEmpty()) id = app.read { newId() }
                    val p = Payment(id, method.code, number(amount, 2, "amount"), if (method == Method.Cash) "" else reference)
                    app.write { recordPayment(row.id, p) }
                    onClose()
                }
            }, enabled = !action.busy) { Text(stringResource(R.string.save)) }
        },
        dismissButton = { TextButton(onClose) { Text(stringResource(R.string.close)) } },
    )
}

@Composable
private fun CancelBill(id: String, onClose: () -> Unit) {
    val app = LocalApp.current
    val action = rememberAction()
    var reason by rememberSaveable { mutableStateOf("") }
    AlertDialog(
        onDismissRequest = onClose,
        title = { Text(stringResource(R.string.cancel_bill)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(stringResource(R.string.cancel_bill_text))
                Field(reason, { reason = it }, stringResource(R.string.reason), caps = KeyboardCapitalization.Sentences)
                ErrorBox(action.error)
            }
        },
        confirmButton = {
            TextButton({
                action.run {
                    app.write { cancelBill(id, reason) }
                    onClose()
                }
            }, enabled = !action.busy) { Text(stringResource(R.string.cancel_bill)) }
        },
        dismissButton = { TextButton(onClose) { Text(stringResource(R.string.keep)) } },
    )
}

/** Shows the PDF itself, so what the owner sees is what the customer gets. */
@Composable
fun PdfScreen(id: String, onBack: () -> Unit) {
    val context = LocalContext.current
    val width = LocalResources.current.displayMetrics.widthPixels.coerceIn(720, 1440)
    val state by rememberLoad(id) {
        val number = read { bill(id) }.row.number
        val file = billFile(context, id, number)
        Triple(number, file, withContext(Dispatchers.IO) { pdfPages(file, width) })
    }
    val ready = (state as? Load.Ready)?.value
    Screen(ready?.first ?: stringResource(R.string.see_bill), onBack, actions = {
        if (ready != null) TextButton({ shareBill(context, ready.second, ready.first) }) { Text(stringResource(R.string.share)) }
    }) { pad ->
        LazyColumn(Modifier.padding(pad), contentPadding = PaddingValues(12.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            if (ready == null) item { Loaded(state) {} }
            else itemsIndexed(ready.third) { i, page ->
                Image(
                    page.asImageBitmap(), stringResource(R.string.page_of, i + 1, ready.third.size),
                    Modifier.fillMaxWidth(), contentScale = ContentScale.FillWidth,
                )
            }
        }
    }
}
