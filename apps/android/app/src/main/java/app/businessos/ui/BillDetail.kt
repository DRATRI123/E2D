package app.businessos.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import app.businessos.R
import app.businessos.device.device
import app.businessos.device.language
import app.businessos.device.shareText
import java.io.File
import uniffi.bos_core.BillDetail
import uniffi.bos_core.BillRow
import uniffi.bos_core.DocStatus
import uniffi.bos_core.DocType
import uniffi.bos_core.Prescription
import uniffi.bos_core.Totals
import uniffi.bos_core.formatPercent

private enum class Doing { Nothing, Pay, Advance, Cancel, Close, WriteOff, Print, Share, Qr, Prescription }

@Composable
fun BillScreen(id: String, isNew: Boolean, onBack: () -> Unit, open: (String) -> Unit) {
    val app = LocalApp.current
    val lang = language()
    val state by rememberLoad(id, lang) { read { bill(id, lang) } }
    val action = rememberAction()
    val bill = (state as? Load.Ready)?.value
    Screen(bill?.row?.number.orEmpty(), onBack, bottom = {
        if (isNew) BottomArea {
            SecondButton(stringResource(R.string.next_bill), Modifier.fillMaxWidth()) {
                action.run {
                    app.cart.start(DocType.TAX_INVOICE)
                    onBack()
                    open("newbill")
                }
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
    val context = device()
    val action = rememberAction()
    var doing by remember { mutableStateOf(Doing.Nothing) }
    val row = b.row
    val live = row.status != DocStatus.CANCELLED
    val buying = row.docType.isPurchase
    val done = { doing = Doing.Nothing }
    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
        if (isNew) Text(
            stringResource(if (row.isBill) R.string.bill_saved else R.string.document_saved),
            Modifier.semantics { liveRegion = LiveRegionMode.Polite },
            MaterialTheme.colorScheme.primary, style = MaterialTheme.typography.titleLarge,
        )
        Head(b)
        ErrorBox(action.error)
        Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            MainButton(stringResource(R.string.share), action, Modifier.weight(1f)) { doing = Doing.Share }
            MainButton(stringResource(R.string.print), action, Modifier.weight(1f)) { doing = Doing.Print }
        }
        SecondButton(stringResource(R.string.see_bill), Modifier.fillMaxWidth()) { open("pdf/${row.id}") }
        if (row.due > 0) SecondButton(stringResource(if (buying) R.string.pay_supplier else R.string.take_payment), Modifier.fillMaxWidth()) { doing = Doing.Pay }
        if (b.upiLink != null && !buying) SecondButton(stringResource(R.string.show_upi_qr), Modifier.fillMaxWidth()) { doing = Doing.Qr }
        for (next in b.next) SecondButton(stringResource(R.string.make_new, next.label()), Modifier.fillMaxWidth()) {
            action.run {
                if (buying) app.purchase.show(app.read { convertPurchase(row.id, next) }) else app.cart.show(app.read { convert(row.id, next) })
                open(if (buying) "newpurchase" else "newbill")
            }
        }
        Items(b)
        if (b.payments.isNotEmpty()) Payments(b, open)
        if (b.linked.isNotEmpty()) {
            Section(stringResource(R.string.linked_documents))
            Panel {
                for (l in b.linked) MenuRow(
                    l.docType.label() + " " + l.number, if (l.cancelled) stringResource(R.string.cancelled) else null,
                ) { open("bill/${l.id}") }
            }
        }
        Attachments("document", row.id)
        val pharmacy by rememberLoad { read { packs().pharmacy == true } }
        val goods = row.isBill || row.docType == DocType.DELIVERY_CHALLAN
        val listName = stringResource(R.string.packing_list)
        Section(stringResource(R.string.more_actions))
        Panel {
            if (goods || row.docType == DocType.CREDIT_NOTE) {
                MenuRow(stringResource(R.string.eway_and_einvoice), stringResource(R.string.eway_and_einvoice_help)) { open("papers/${row.id}") }
            }
            if (goods) MenuRow(listName, stringResource(R.string.packing_list_help)) {
                app.export("$listName ${row.number}.pdf") { File(it).writeBytes(packingList(row.id, setting("bill_language") ?: "en", docSettings().print)) }
                open("downloads")
            }
            if (row.isBill && (pharmacy as? Load.Ready)?.value == true) {
                MenuRow(stringResource(R.string.prescription), stringResource(R.string.prescription_look_help)) { doing = Doing.Prescription }
            }
            if (row.isBill || row.docType in REPEATS) MenuRow(stringResource(R.string.repeat_bill), stringResource(R.string.repeat_bill_help)) {
                action.run {
                    app.cart.show(app.read { duplicate(row.id) })
                    open("newbill")
                }
            }
            if (row.docType == DocType.PURCHASE_INVOICE || row.docType == DocType.PURCHASE_ORDER) {
                MenuRow(stringResource(R.string.order_again), stringResource(R.string.order_again_help)) {
                    action.run {
                        app.purchase.show(app.read { convertPurchase(row.id, null) })
                        open("newpurchase")
                    }
                }
            }
            if (live && row.docType == DocType.PURCHASE_INVOICE) {
                MenuRow(stringResource(R.string.return_to_supplier), stringResource(R.string.return_to_supplier_help)) { open("note/${row.id}") }
            }
            if (live && row.isBill) MenuRow(stringResource(R.string.return_goods), stringResource(R.string.return_goods_help)) { open("note/${row.id}") }
            if (live && row.due > 0 && b.partyId != null) {
                MenuRow(stringResource(R.string.use_advance), stringResource(if (buying) R.string.use_paid_ahead_help else R.string.use_advance_help)) { doing = Doing.Advance }
            }
            if (live && row.due > 0) MenuRow(stringResource(R.string.write_off), stringResource(R.string.write_off_help)) { doing = Doing.WriteOff }
            if (row.status == DocStatus.OPEN || row.status == DocStatus.PARTLY_DONE || row.status == DocStatus.EXPIRED) {
                MenuRow(stringResource(R.string.close_document), stringResource(R.string.close_document_help)) { doing = Doing.Close }
            }
            if (live) MenuRow(stringResource(R.string.cancel_document)) { doing = Doing.Cancel }
        }
    }
    when (doing) {
        Doing.Nothing -> {}
        Doing.Prescription -> PrescriptionView(row.id, done)
        Doing.Pay -> TakePayment(row, done)
        Doing.Advance -> UseAdvance(b, done)
        Doing.WriteOff -> AskReason(
            stringResource(R.string.write_off), stringResource(R.string.write_off_text, rupees(row.due)), done,
        ) { app.write { writeOff(row.id, it) } }
        Doing.Close -> AskReason(stringResource(R.string.close_document), stringResource(R.string.close_document_help), done) {
            app.write { closeDocument(row.id, it) }
        }
        Doing.Cancel -> CancelDocument(b, done)
        Doing.Qr -> UpiQr(b.upiLink.orEmpty(), row.due, done)
        Doing.Print -> PrintDialog(row.id, row.number, done, open)
        Doing.Share -> ShareDialog(row.id, row.number, done) { shareText(context, b.shareText) }
    }
}

private val REPEATS = listOf(DocType.QUOTATION, DocType.ESTIMATE, DocType.PRO_FORMA, DocType.SALES_ORDER, DocType.DELIVERY_CHALLAN)

@Composable
private fun Head(b: BillDetail) = Panel {
    val row = b.row
    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Text(buyer(row), style = MaterialTheme.typography.titleMedium)
        if (b.buyerPhone.isNotEmpty()) Muted(b.buyerPhone)
        Muted(row.docType.label() + " · " + day(row.date))
        if (row.refNumber.isNotEmpty()) Muted(stringResource(R.string.bill_number) + ": " + row.refNumber)
        if (b.against.isNotEmpty()) Muted(stringResource(R.string.for_bill, b.against))
        row.dueDate?.let {
            Muted(
                stringResource(if (row.isBill || row.docType == DocType.PURCHASE_INVOICE) R.string.due_date else if (row.docType.isPurchase) R.string.expected_on else R.string.valid_until) +
                    ": " + day(it),
            )
        }
        AmountRow(stringResource(R.string.total), rupees(row.payablePaise), strong = true)
        BillStatusChip(row)
        if (b.notes.isNotEmpty()) Muted(b.notes)
        if (b.cancelReason.isNotEmpty()) Muted(stringResource(R.string.reason) + ": " + b.cancelReason)
        b.profit?.let { Muted(stringResource(R.string.profit_of_bill, rupees(it))) }
    }
}

@Composable
private fun Items(b: BillDetail) {
    Section(pluralStringResource(R.plurals.items, b.items.size, b.items.size))
    Panel {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            for (i in b.items) Column {
                AmountRow(i.name, rupees(i.total))
                val free = if (i.freeQtyE3 > 0) " + " + stringResource(R.string.free_of, quantity(i.freeQtyE3, i.unit)) else ""
                val gst = if (i.rateBp > 0) " · " + stringResource(R.string.gst_percent, formatPercent(i.rateBp)) else ""
                Muted("${quantity(i.qtyE3, i.unit)} × ${price(i.unitPriceE4)}$free$gst")
            }
            for (c in b.charges) AmountRow(c.name, rupees(c.total))
            HorizontalDivider()
            TotalsRows(b.totals)
        }
    }
}

@Composable
private fun Payments(b: BillDetail, open: (String) -> Unit) {
    Section(stringResource(if (b.row.docType == DocType.CREDIT_NOTE) R.string.used_for else R.string.payments))
    Panel {
        for (p in b.payments) {
            val money = p.kind == DocType.RECEIPT_VOUCHER || p.kind == DocType.REFUND_VOUCHER || p.kind == DocType.PAYMENT_VOUCHER
            val name = if (money) methodName(p.method) else p.kind.label()
            MenuRow(name + " · " + rupees(p.amountPaise), listOf(day(p.date), p.number, p.reference).filter { it.isNotEmpty() }.joinToString(" · ")) {
                open(if (money) "payment/${p.id}" else "bill/${p.id}")
            }
        }
    }
}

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
private fun TakePayment(row: uniffi.bos_core.BillRow, onClose: () -> Unit) {
    val app = LocalApp.current
    val pay = rememberPay(row.due)
    Ask(stringResource(R.string.take_payment), stringResource(R.string.save), onClose, pay.value.copy(id = ""), onYes = {
        val p = app.input(pay)
        app.write { recordPayment(row.id, p) }
    }) {
        Text(stringResource(R.string.still_to_pay, rupees(row.due)))
        PayFields(pay)
    }
}

@Composable
private fun UseAdvance(b: BillDetail, onClose: () -> Unit) {
    val app = LocalApp.current
    val party by rememberLoad(b.partyId) { read { party(b.partyId.orEmpty()) } }
    val advance = (party as? Load.Ready)?.value?.let { if (b.row.docType.isPurchase) it.paidAheadPaise else it.advancePaise } ?: 0
    var amount by rememberSaveable(advance) { mutableStateOf(plain(minOf(advance, b.row.due), 2)) }
    Ask(stringResource(R.string.use_advance), stringResource(R.string.save), onClose, amount, advance > 0, onYes = {
        val paise = number(amount, 2, "amount")
        app.write { useAdvance(b.row.id, paise) }
    }) {
        Loaded(party) { Text(stringResource(R.string.advance_left, rupees(advance))) }
        if (advance > 0) MoneyField(amount, { amount = it }, stringResource(R.string.amount))
    }
}

/** Cancelling a paid bill asks what happens to the money. */
@Composable
private fun CancelDocument(b: BillDetail, onClose: () -> Unit) {
    val app = LocalApp.current
    val paid = b.payments.filter { it.kind == DocType.RECEIPT_VOUCHER || it.kind == DocType.PAYMENT_VOUCHER }.sumOf { it.amountPaise }
    val pay = rememberPay(paid)
    var reason by rememberSaveable { mutableStateOf("") }
    // A walk-in buyer has no account that could keep an advance.
    var back by rememberSaveable { mutableStateOf(b.partyId == null) }
    val buying = b.row.docType == DocType.PURCHASE_INVOICE
    val settles = b.row.isBill || buying
    val title = stringResource(R.string.cancel_document)
    Ask(title, title, onClose, reason to pay.value.copy(id = ""), reason.isNotBlank(), stringResource(R.string.keep), {
        val refund = if (settles && paid > 0 && back) app.input(pay) else null
        app.write { cancelBill(b.row.id, reason, refund) }
    }) {
        Text(stringResource(if (b.row.isBill) R.string.cancel_bill_text else if (buying) R.string.cancel_purchase_text else R.string.cancel_document_text))
        Field(reason, { reason = it }, stringResource(R.string.reason), caps = KeyboardCapitalization.Sentences)
        if (settles && paid > 0) {
            Text(stringResource(if (buying) R.string.already_paid_supplier else R.string.already_paid, rupees(paid)))
            if (b.partyId != null) Chips(
                listOf("advance" to stringResource(R.string.keep_as_advance), "back" to stringResource(if (buying) R.string.money_came_back else R.string.give_back)),
                if (back) "back" else "advance",
            ) { back = it == "back" }
            if (back) PayFields(pay, null)
        }
    }
}
