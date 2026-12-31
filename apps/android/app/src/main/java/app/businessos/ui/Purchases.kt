package app.businessos.ui

import androidx.activity.compose.BackHandler
import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.PrimaryScrollableTabRow
import androidx.compose.material3.Tab
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import app.businessos.BuyLine
import app.businessos.R
import app.businessos.buyLine
import kotlinx.coroutines.launch
import uniffi.bos_core.BatchInput
import uniffi.bos_core.BillFilter
import uniffi.bos_core.BillRow
import uniffi.bos_core.CoreException
import uniffi.bos_core.Discount
import uniffi.bos_core.DocType
import uniffi.bos_core.Group
import uniffi.bos_core.Mismatch
import uniffi.bos_core.PaymentInput
import uniffi.bos_core.PurchaseInput
import uniffi.bos_core.PurchasePreview
import uniffi.bos_core.formatQuantity
import uniffi.bos_core.parseNumber

private enum class BuyList(val group: Group, val start: DocType?, @StringRes val label: Int) {
    Bills(Group.PURCHASES, DocType.PURCHASE_INVOICE, R.string.purchase_bills),
    Orders(Group.PURCHASE_ORDERS, DocType.PURCHASE_ORDER, R.string.list_orders),
    Receipts(Group.GOODS_RECEIPTS, DocType.GOODS_RECEIPT, R.string.goods_received),
    Returns(Group.PURCHASE_RETURNS, null, R.string.list_notes),
    Reverse(Group.REVERSE_CHARGE, null, R.string.reverse_charge),
}

@Composable
fun PurchasesScreen(onBack: () -> Unit, open: (String) -> Unit) {
    val app = LocalApp.current
    val action = rememberAction()
    var list by rememberSaveable { mutableStateOf(BuyList.Bills) }
    var query by rememberSaveable { mutableStateOf("") }
    var unpaid by rememberSaveable { mutableStateOf(false) }
    val paged = rememberPaged<BillRow>(list, query, unpaid) { last ->
        read { bills(BillFilter(list.group, null, query, unpaid && list == BuyList.Bills), last?.id, PAGE.toUInt()) }
    }
    fun start(type: DocType) = action.run {
        app.purchase.start(type)
        open("newpurchase")
    }
    Screen(stringResource(R.string.purchases), onBack, actions = {
        list.start?.let { type ->
            IconButton({ start(type) }) { Icon(Icons.Filled.Add, stringResource(R.string.make_new, type.label())) }
        }
    }) { pad ->
        Column(Modifier.padding(pad)) {
            PrimaryScrollableTabRow(list.ordinal, edgePadding = 16.dp) {
                for (l in BuyList.entries) Tab(list == l, { list = l }, text = { Text(stringResource(l.label)) })
            }
            SearchField(query, { query = it }, Modifier.padding(horizontal = 16.dp, vertical = 8.dp))
            if (list == BuyList.Bills) FilterChip(
                unpaid, { unpaid = !unpaid }, { Text(stringResource(R.string.only_unpaid)) }, Modifier.padding(horizontal = 16.dp),
            )
            ErrorBox(action.error, Modifier.padding(16.dp))
            LazyColumn(contentPadding = PaddingValues(bottom = 24.dp)) {
                if (app.purchase.lines.isNotEmpty()) item {
                    Panel(Modifier.padding(16.dp), { open("newpurchase") }) {
                        Column(Modifier.padding(16.dp)) {
                            StatusChip(stringResource(R.string.not_saved_yet), Tone.Warn)
                            Text(app.purchase.head.docType.label() + " · " + (app.purchase.supplier?.name ?: ""))
                        }
                    }
                }
                pagedRows(paged, empty = {
                    if (query.isNotEmpty()) return@pagedRows NothingFound(query)
                    val type = list.start
                    EmptyBox(
                        R.drawable.ic_bill, stringResource(R.string.nothing_here),
                        stringResource(if (type == null) R.string.no_notes_text else R.string.no_purchases_text),
                        if (type == null) null else stringResource(R.string.make_new, type.label()) to { start(type) },
                    )
                }) { BillListRow(it) { open("bill/${it.id}") } }
            }
        }
    }
}

private enum class Asking { Nothing, Supplier, Items, Charge, Discount, Options }

@Composable
fun NewPurchaseScreen(onBack: () -> Unit, onSaved: (String) -> Unit) {
    val app = LocalApp.current
    val desk = app.purchase
    val scope = rememberCoroutineScope()
    val saving = rememberAction()
    var asking by rememberSaveable { mutableStateOf(Asking.Nothing) }
    var editing by rememberSaveable { mutableStateOf<Int?>(null) }
    var fresh by remember { mutableStateOf<BuyLine?>(null) }
    val lines = desk.lines.toList()
    val head = desk.head
    val preview by rememberLoad(lines, desk.supplier, head) {
        val p = desk.toInput()
        if (p.lines.isEmpty() || p.partyId.isEmpty()) null else read { previewPurchase(p) }
    }
    fun change(edit: (PurchaseInput) -> PurchaseInput) {
        scope.launch { desk.change(edit) }
    }
    val new = fresh
    if (new != null) return BuyLineForm(new, head.docType, { fresh = null }) {
        desk.put(desk.lines.size, it)
        fresh = null
    }
    val at = editing
    if (at != null && at in lines.indices) return BuyLineForm(lines[at], head.docType, { editing = null }) {
        desk.put(at, it)
        editing = null
    }
    when (asking) {
        Asking.Supplier -> return SupplierPicker({ asking = Asking.Nothing }) {
            desk.choose(it)
            asking = Asking.Nothing
        }
        Asking.Items -> return ProductPicker(stringResource(R.string.add_items), { asking = Asking.Nothing }) { p, unit, qty ->
            fresh = BuyLine(p, buyLine(p, unit, qty))
        }
        Asking.Options -> return PurchaseOptions(head, { asking = Asking.Nothing }, ::change)
        else -> {}
    }
    Screen(head.docType.label(), onBack, actions = {
        if (lines.isNotEmpty()) TextButton({ scope.launch { desk.start(head.docType) } }) { Text(stringResource(R.string.clear)) }
    }, bottom = { if (lines.isNotEmpty()) PurchaseSave((preview as? Load.Ready)?.value, saving, onSaved) }) { pad ->
        LazyColumn(Modifier.padding(pad), contentPadding = PaddingValues(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            item {
                Panel(onClick = { asking = Asking.Supplier }) {
                    Column(Modifier.padding(16.dp)) {
                        Muted(stringResource(R.string.supplier))
                        Text(desk.supplier?.name ?: stringResource(R.string.choose_supplier), style = MaterialTheme.typography.titleMedium)
                    }
                }
            }
            if (head.docType != DocType.PURCHASE_ORDER) item {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    var number by rememberSaveable(head.id) { mutableStateOf(head.refNumber) }
                    Field(number, { v ->
                        number = v
                        change { it.copy(refNumber = v) }
                    }, stringResource(R.string.bill_number), caps = KeyboardCapitalization.Characters)
                    DateField(stringResource(R.string.bill_date), head.refDate, canClear = true) { d -> change { it.copy(refDate = d) } }
                }
            }
            if (lines.isEmpty()) item {
                EmptyBox(R.drawable.ic_box, stringResource(R.string.bill_no_items), stringResource(R.string.purchase_items_text), stringResource(R.string.add_items) to { asking = Asking.Items })
            }
            itemsIndexed(lines, key = { i, l -> "$i ${l.product.id}" }) { i, l ->
                BuyLinePanel(l, (preview as? Load.Ready)?.value?.lineTotals?.getOrNull(i)) { editing = i }
            }
            if (lines.isNotEmpty()) {
                item {
                    Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                        SecondButton(stringResource(R.string.add_items), Modifier.weight(1f)) { asking = Asking.Items }
                        SecondButton(stringResource(R.string.discount), Modifier.weight(1f)) { asking = Asking.Discount }
                    }
                }
                if (head.docType != DocType.GOODS_RECEIPT) item {
                    head.charges.forEachIndexed { i, c ->
                        MenuRow(c.name + " · " + rupees(c.amountPaise), stringResource(R.string.tap_to_remove)) {
                            change { it.copy(charges = it.charges.filterIndexed { n, _ -> n != i }) }
                        }
                    }
                    SecondButton(stringResource(R.string.add_freight), Modifier.fillMaxWidth()) { asking = Asking.Charge }
                }
                item {
                    Panel(onClick = { asking = Asking.Options }) {
                        Column(Modifier.padding(16.dp)) {
                            Text(stringResource(R.string.purchase_options), style = MaterialTheme.typography.titleSmall)
                            Muted(stringResource(R.string.purchase_options_help))
                        }
                    }
                }
                item { Loaded(preview) { p -> if (p != null) PurchaseTotals(p) } }
            }
        }
    }
    if (asking == Asking.Discount) BillDiscount(head.discount, { asking = Asking.Nothing }) { d -> desk.change { it.copy(discount = d) } }
    if (asking == Asking.Charge) AddCharge({ asking = Asking.Nothing }) { c -> desk.change { it.copy(charges = it.charges + c) } }
}

@Composable
private fun BuyLinePanel(l: BuyLine, total: Long?, onClick: () -> Unit) = Panel(onClick = onClick) {
    Column(Modifier.padding(16.dp)) {
        AmountRow(l.product.name, total?.let(::rupees) ?: "")
        val free = if (l.line.freeQtyE3 > 0) " + " + stringResource(R.string.free_of, quantity(l.line.freeQtyE3, l.line.unit)) else ""
        Muted("${quantity(l.line.qtyE3, l.line.unit)} × ${price(l.line.unitPriceE4)}$free")
        val b = l.line.batch
        if (b.batchNo.isNotEmpty()) Muted(b.batchNo + (b.expiresOn?.let { " · " + day(it) } ?: ""))
        if (l.line.serials.isNotEmpty()) Muted(l.line.serials.joinToString())
    }
}

@Composable
private fun PurchaseTotals(p: PurchasePreview) = Panel {
    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
        TotalsRows(p.totals)
        if (p.claimable > 0) AmountRow(stringResource(R.string.claimable_gst), rupees(p.claimable))
        if (p.reverseTax > 0) AmountRow(stringResource(R.string.reverse_tax), rupees(p.reverseTax))
        for (d in p.differences) Text(
            when (d.kind) {
                Mismatch.QUANTITY -> stringResource(R.string.differs_quantity, d.name, formatQuantity(d.before), formatQuantity(d.now))
                Mismatch.PRICE -> stringResource(R.string.differs_price, d.name, price(d.before), price(d.now))
                Mismatch.DEARER -> stringResource(R.string.differs_dearer, d.name, price(d.before), price(d.now))
            }, color = LocalWarning.current,
        )
        Muted(stringResource(R.string.ask_accountant))
    }
}

@Composable
private fun PurchaseSave(p: PurchasePreview?, action: Action, onSaved: (String) -> Unit) {
    val app = LocalApp.current
    val desk = app.purchase
    val isBill = desk.head.docType == DocType.PURCHASE_INVOICE
    var method by rememberSaveable { mutableStateOf<Method?>(null) }
    val state by rememberLoad(desk.supplier?.id) { desk.supplier?.let { s -> read { party(s.id) } } }
    val ahead = (state as? Load.Ready)?.value?.paidAheadPaise ?: 0
    var useAhead by rememberSaveable(desk.supplier?.id) { mutableStateOf(true) }
    val payable = p?.totals?.payable ?: 0
    val credit = if (isBill && useAhead) minOf(ahead, payable) else 0
    BottomArea {
        ErrorBox(action.error)
        if (desk.supplier == null) Muted(stringResource(R.string.choose_supplier))
        if (isBill) {
            if (ahead > 0) SwitchRow(stringResource(R.string.use_advance_of, rupees(ahead)), useAhead) { useAhead = it }
            MethodChips(method, allowLater = true) { method = it }
        }
        MainButton(if (p == null) stringResource(R.string.save) else stringResource(R.string.save_of, rupees(payable)), action, enabled = p != null) {
            action.run {
                val m = method?.takeIf { isBill && payable > credit }
                val pay = if (m == null) listOf() else listOf(PaymentInput(app.read { newId() }, m.code, payable - credit, ""))
                onSaved(desk.save(pay, credit))
            }
        }
    }
    ClearErrorOn(action, p, method)
}

/** Everything about one product on a purchase, also batch, expiry and serial numbers. */
@Composable
private fun BuyLineForm(old: BuyLine, type: DocType, onBack: () -> Unit, onDone: suspend (BuyLine?) -> Unit) {
    BackHandler(onBack = onBack)
    val action = rememberAction()
    val p = old.product
    val l = old.line
    val units by rememberLoad(p.id) { read { units(p.id) } }
    var unit by rememberSaveable { mutableStateOf(l.unit.ifEmpty { p.unit }) }
    var qty by rememberSaveable { mutableStateOf(plain(l.qtyE3, 3)) }
    var free by rememberSaveable { mutableStateOf(plain(l.freeQtyE3, 3)) }
    var cost by rememberSaveable { mutableStateOf(plain(l.unitPriceE4, 4)) }
    var includes by rememberSaveable { mutableStateOf(l.priceIncludesTax) }
    var percent by rememberSaveable { mutableStateOf(l.discount !is Discount.Amount) }
    var discount by rememberSaveable { mutableStateOf(discountText(l.discount)) }
    var batch by rememberSaveable { mutableStateOf(l.batch.batchNo) }
    var made by rememberSaveable { mutableStateOf(l.batch.madeOn) }
    var expires by rememberSaveable { mutableStateOf(l.batch.expiresOn) }
    var mrp by rememberSaveable { mutableStateOf(plain(l.batch.mrpPaise ?: p.mrpPaise ?: 0, 2)) }
    var serials by rememberSaveable { mutableStateOf(l.serials.joinToString("\n")) }
    var short by rememberSaveable { mutableStateOf(plain(l.shortE3, 3)) }
    var damaged by rememberSaveable { mutableStateOf(plain(l.damagedE3, 3)) }
    val goods = type != DocType.PURCHASE_ORDER
    ClearErrorOn(action, qty, free, cost, discount, batch, made, expires, mrp, serials, short, damaged)
    FormScreen(p.name, onBack, bottom = {
        BottomArea {
            ErrorBox(action.error)
            MainButton(stringResource(R.string.done), action) {
                action.run {
                    val n = number(qty, 3, "quantity")
                    if (n <= 0) throw CoreException.Failed("bad_quantity", "")
                    val b = if (goods && p.hasBatches) BatchInput(batch.trim(), made, expires, number(mrp, 2, "mrp").takeIf { it > 0 }) else BatchInput()
                    onDone(BuyLine(p, l.copy(
                        qtyE3 = n, freeQtyE3 = number(free, 3, "quantity"), unit = unit, unitPriceE4 = number(cost, 4, "price"),
                        priceIncludesTax = includes, discount = toDiscount(discount, percent), batch = b,
                        serials = if (goods) serials.lines().map(String::trim).filter(String::isNotEmpty) else listOf(),
                        shortE3 = number(short, 3, "quantity"), damagedE3 = number(damaged, 3, "quantity"),
                    )))
                }
            }
        }
    }) {
        val known = (units as? Load.Ready)?.value.orEmpty()
        if (known.isNotEmpty()) UnitChips(p.unit, known, unit) { unit = it }
        Field(qty, { qty = it }, stringResource(if (type == DocType.GOODS_RECEIPT) R.string.good_pieces else R.string.quantity), type = KeyboardType.Decimal, suffix = unit)
        if (type == DocType.GOODS_RECEIPT) {
            Field(short, { short = it }, stringResource(R.string.pieces_missing), type = KeyboardType.Decimal, suffix = unit)
            Field(damaged, { damaged = it }, stringResource(R.string.pieces_damaged), type = KeyboardType.Decimal, suffix = unit)
        }
        MoneyField(cost, { cost = it }, stringResource(R.string.purchase_price_for, unit))
        SwitchRow(stringResource(R.string.price_includes_gst), includes) { includes = it }
        Field(free, { free = it }, stringResource(R.string.free_quantity), type = KeyboardType.Decimal, suffix = unit)
        DiscountFields(discount, percent, { discount = it }) { percent = it }
        if (goods && p.hasBatches) BatchFields(batch, { batch = it }, made, { made = it }, expires, { expires = it }, mrp) { mrp = it }
        if (goods && p.tracking == "serial") SerialField(serials) { serials = it }
        TextButton({ action.run { onDone(null) } }) { Text(stringResource(R.string.remove_from_purchase)) }
    }
}

@Composable
fun BatchFields(
    batch: String, onBatch: (String) -> Unit, made: String?, onMade: (String?) -> Unit, expires: String?, onExpires: (String?) -> Unit,
    mrp: String, onMrp: (String) -> Unit,
) {
    Section(stringResource(R.string.batch))
    Field(batch, onBatch, stringResource(R.string.batch_no), caps = KeyboardCapitalization.Characters)
    DateField(stringResource(R.string.expiry), expires, canClear = true, onPick = onExpires)
    DateField(stringResource(R.string.made_on_date), made, canClear = true, onPick = onMade)
    MoneyField(mrp, onMrp, stringResource(R.string.mrp_optional))
}

@Composable
fun SerialField(text: String, onChange: (String) -> Unit) {
    var scanning by remember { mutableStateOf(false) }
    Field(text, onChange, stringResource(R.string.serial_numbers), caps = KeyboardCapitalization.Characters, lines = 8,
        help = stringResource(R.string.one_per_line), limit = 20_000, trailing = {
            IconButton({ scanning = true }) { Icon(painterResource(R.drawable.ic_scan), stringResource(R.string.scan_barcode)) }
        })
    if (scanning) Scanner({ scanning = false }) { onChange((text.trimEnd() + "\n" + it).trim()) }
}

@Composable
private fun PurchaseOptions(head: PurchaseInput, onBack: () -> Unit, change: ((PurchaseInput) -> PurchaseInput) -> Unit) {
    BackHandler(onBack = onBack)
    val isBill = head.docType == DocType.PURCHASE_INVOICE
    FormScreen(stringResource(R.string.purchase_options), onBack) {
        DateField(stringResource(if (isBill) R.string.due_date else R.string.expected_on), head.dueDate, canClear = true) { d -> change { it.copy(dueDate = d) } }
        if (isBill) {
            DateField(stringResource(R.string.date_in_books), head.date, stringResource(R.string.date_in_books_help), canClear = true) { d -> change { it.copy(date = d) } }
            SwitchRow(stringResource(R.string.without_gst), head.withoutTax, stringResource(R.string.without_gst_help)) { on -> change { it.copy(withoutTax = on) } }
            SwitchRow(stringResource(R.string.claim_gst), head.claimCredit, stringResource(R.string.claim_gst_help)) { on -> change { it.copy(claimCredit = on) } }
            SwitchRow(stringResource(R.string.reverse_charge), head.reverseCharge, stringResource(R.string.reverse_charge_help)) { on -> change { it.copy(reverseCharge = on) } }
            var total by rememberSaveable { mutableStateOf(plain(head.supplierTotal ?: 0, 2)) }
            MoneyField(total, { v ->
                total = v
                if (v.isBlank() || parseNumber(v, 2u) != null) change { it.copy(supplierTotal = parseNumber(v, 2u)) }
            }, stringResource(R.string.supplier_total), help = stringResource(R.string.supplier_total_help))
        }
        var notes by rememberSaveable { mutableStateOf(head.notes) }
        Field(notes, { v ->
            notes = v
            change { it.copy(notes = v) }
        }, stringResource(R.string.notes), caps = KeyboardCapitalization.Sentences, lines = 4)
        if (!isBill) {
            var terms by rememberSaveable { mutableStateOf(head.terms) }
            Field(terms, { v ->
                terms = v
                change { it.copy(terms = v) }
            }, stringResource(R.string.terms), caps = KeyboardCapitalization.Sentences, lines = 4)
        }
        Muted(stringResource(R.string.ask_accountant))
    }
}
