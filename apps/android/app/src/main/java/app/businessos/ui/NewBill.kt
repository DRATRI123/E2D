package app.businessos.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.FilterChip
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import app.businessos.CartLine
import app.businessos.R
import app.businessos.Reasons
import kotlinx.coroutines.launch
import uniffi.bos_core.BillPreview
import uniffi.bos_core.ChargeLine
import uniffi.bos_core.Discount
import uniffi.bos_core.DocType
import uniffi.bos_core.PaymentInput

private enum class Pick { Nothing, Customer, Items, Discount, Options }

@Composable
fun NewBillScreen(onBack: () -> Unit, onSaved: (String) -> Unit) {
    val app = LocalApp.current
    val cart = app.cart
    val scope = rememberCoroutineScope()
    var pick by rememberSaveable { mutableStateOf(Pick.Nothing) }
    var editing by rememberSaveable { mutableStateOf<Int?>(null) }
    var clearing by remember { mutableStateOf(false) }
    // It belongs to the whole screen: the save area goes away as soon as the bill is saved.
    val saving = rememberAction()
    val lines = cart.lines.toList()
    // The core works out every amount shown here; the screen adds nothing up itself.
    val preview by rememberLoad(lines, cart.party, cart.head) {
        val bill = cart.toBill()
        if (lines.isEmpty()) null else read { previewBill(bill) }
    }

    when (pick) {
        Pick.Customer -> return CustomerPicker({ pick = Pick.Nothing }) {
            cart.choose(it)
            pick = Pick.Nothing
        }
        Pick.Items -> return ItemPicker { pick = Pick.Nothing }
        Pick.Options -> return BillOptions { pick = Pick.Nothing }
        else -> {}
    }
    val type = cart.head.docType
    Screen(if (type == DocType.TAX_INVOICE) stringResource(R.string.new_bill) else type.label(), onBack, actions = {
        if (lines.isNotEmpty()) {
            TextButton({
                scope.launch {
                    cart.start(DocType.TAX_INVOICE)
                    onBack()
                }
            }) { Text(stringResource(R.string.hold)) }
            TextButton({ clearing = true }) { Text(stringResource(R.string.clear)) }
        }
    }, bottom = { if (lines.isNotEmpty()) SaveArea(preview, saving, onSaved) }) { pad ->
        LazyColumn(Modifier.padding(pad), contentPadding = PaddingValues(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            item {
                Panel(onClick = { pick = Pick.Customer }) {
                    Column(Modifier.padding(16.dp)) {
                        Muted(stringResource(R.string.customer))
                        Text(cart.party?.name ?: stringResource(R.string.walk_in), style = MaterialTheme.typography.titleMedium)
                        cart.party?.phone?.takeIf { it.isNotEmpty() }?.let { Muted(it) }
                    }
                }
            }
            if (lines.isEmpty()) item {
                EmptyBox(
                    R.drawable.ic_box, stringResource(R.string.bill_no_items), stringResource(R.string.bill_no_items_text),
                    stringResource(R.string.add_items) to { pick = Pick.Items },
                )
            }
            itemsIndexed(lines, key = { i, l -> "$i ${l.product.id}" }) { i, line ->
                val total = (preview as? Load.Ready)?.value?.lineTotals?.getOrNull(i)
                BillLinePanel(line, total, onEdit = { editing = i }) { change ->
                    scope.launch { cart.change(i, line.copy(qty = line.qty + change)) }
                }
            }
            if (lines.isNotEmpty()) {
                item {
                    Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                        SecondButton(stringResource(R.string.add_items), Modifier.weight(1f)) { pick = Pick.Items }
                        SecondButton(stringResource(R.string.discount), Modifier.weight(1f)) { pick = Pick.Discount }
                    }
                }
                item {
                    val needed = (preview as? Load.Ready)?.value?.prescriptionFor.orEmpty()
                    PrescriptionPanel(cart.head.prescription, needed) { p -> scope.launch { cart.change { it.copy(prescription = p) } } }
                }
                item { OptionsPanel(cart.head) { pick = Pick.Options } }
                item { Loaded(preview) { p -> if (p != null) TotalsPanel(p, cart.head.charges) } }
            }
        }
    }
    editing?.let { i ->
        val line = lines.getOrNull(i)
        if (line == null) editing = null else LineEditor(line, { editing = null }) { cart.change(i, it) }
    }
    if (pick == Pick.Discount) BillDiscount(cart.head.discount, { pick = Pick.Nothing }) { d -> cart.change { it.copy(discount = d) } }
    if (clearing) AlertDialog(
        onDismissRequest = { clearing = false },
        title = { Text(stringResource(R.string.clear_bill)) },
        confirmButton = {
            TextButton({
                clearing = false
                scope.launch { cart.clear() }
            }) { Text(stringResource(R.string.clear)) }
        },
        dismissButton = { TextButton({ clearing = false }) { Text(stringResource(R.string.keep)) } },
    )
}

@Composable
private fun BillLinePanel(line: CartLine, total: Long?, onEdit: () -> Unit, onStep: (Long) -> Unit) = Panel(onClick = onEdit) {
    Column(Modifier.padding(start = 16.dp, top = 12.dp, end = 16.dp, bottom = 4.dp)) {
        AmountRow(line.product.name, total?.let(::rupees) ?: "…")
        Row(Modifier.fillMaxWidth(), Arrangement.SpaceBetween, Alignment.CenterVertically) {
            Muted("${quantity(line.qty, line.unit)} × ${price(line.price)}" + if (line.free > 0) " + " + stringResource(R.string.free_of, quantity(line.free, line.unit)) else "", Modifier.weight(1f))
            val name = line.product.name
            val less = stringResource(R.string.one_less, name)
            val more = stringResource(R.string.one_more, name)
            IconButton({ onStep(-1000) }, Modifier.semantics { contentDescription = less }) {
                Text("−", style = MaterialTheme.typography.titleLarge)
            }
            IconButton({ onStep(1000) }, Modifier.semantics { contentDescription = more }) {
                Text("+", style = MaterialTheme.typography.titleLarge)
            }
        }
    }
}

@Composable
private fun TotalsPanel(p: BillPreview, charges: List<ChargeLine>) = Panel {
    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
        val paid = p.lineTotals.takeLast(charges.size)
        charges.forEachIndexed { i, c -> paid.getOrNull(i)?.let { AmountRow(c.name, rupees(it)) } }
        TotalsRows(p.totals)
        // SPEC: always say why this tax was chosen.
        Muted(stringResource(reasonText(p.reason)))
        if (p.overLimit > 0) Text(stringResource(R.string.over_limit_by, rupees(p.overLimit)), color = LocalWarning.current)
        if (p.expired.isNotEmpty()) Text(stringResource(R.string.expired_goods, p.expired.joinToString()), color = MaterialTheme.colorScheme.error)
        if (p.belowCost.isNotEmpty()) Text(stringResource(R.string.below_cost, p.belowCost.joinToString()), color = LocalWarning.current)
    }
}

private fun reasonText(code: String): Int = when (code) {
    "same_state" -> R.string.why_same_state
    "other_state" -> R.string.why_other_state
    "at_shop" -> R.string.why_at_shop
    "not_registered" -> R.string.why_not_registered
    "composition_scheme" -> R.string.why_composition
    "sez_with_tax", "export_with_tax" -> R.string.why_zero_with_tax
    "sez_without_tax", "export_without_tax" -> R.string.why_zero_without_tax
    else -> R.string.why_exempt
}

/** Payment choice, the oversell question and the Save button. */
@Composable
private fun SaveArea(state: Load<BillPreview?>, action: Action, onSaved: (String) -> Unit) {
    val app = LocalApp.current
    val cart = app.cart
    val preview = (state as? Load.Ready)?.value
    val known = cart.party != null
    val isBill = cart.head.docType == DocType.TAX_INVOICE
    // A walk-in buyer normally pays now; a known customer may pay later.
    var method by rememberSaveable(known) { mutableStateOf(if (known) null else Method.Cash) }
    var split by remember { mutableStateOf<List<PaymentInput>>(emptyList()) }
    var splitting by remember { mutableStateOf(false) }
    var asking by remember { mutableStateOf(false) }
    var useAdvance by rememberSaveable(cart.party?.id) { mutableStateOf(true) }
    val fresh by rememberLoad(cart.party?.id) { cart.party?.let { p -> read { party(p.id) } } }
    val party = (fresh as? Load.Ready)?.value
    val payable = preview?.totals?.payable ?: 0
    val credit = if (isBill && useAdvance) minOf(party?.advancePaise ?: 0, payable) else 0
    val rest = payable - credit
    val paid = if (split.isEmpty()) (if (method == null) 0 else rest) else split.sumOf { it.amountPaise }

    fun save(reasons: Reasons) = action.run {
        val one = method?.takeIf { rest > 0 }?.let { listOf(PaymentInput("", it.code, rest, "")) }
        val payments = if (!isBill) emptyList() else split.ifEmpty { one.orEmpty() }
        onSaved(cart.sell(payments.map { it.copy(id = app.read { newId() }) }, credit, reasons))
    }
    BottomArea {
        ErrorBox(action.error)
        if (isBill) {
            if (party != null && party.duePaise > 0) Muted(stringResource(R.string.earlier_balance, rupees(party.duePaise)))
            if (party != null && party.advancePaise > 0) {
                SwitchRow(stringResource(R.string.use_advance_of, rupees(party.advancePaise)), useAdvance) { useAdvance = it }
            }
            MethodChips(method.takeIf { split.isEmpty() }, allowLater = split.isEmpty(), more = {
                FilterChip(split.isNotEmpty(), { splitting = true }, {
                    Text(
                        if (split.isEmpty()) stringResource(R.string.split_payment)
                        else split.map { methodName(it.method) + " " + rupees(it.amountPaise) }.joinToString(" + "),
                    )
                })
            }) {
                method = it
                split = emptyList()
            }
        }
        MainButton(
            when {
                preview == null -> stringResource(R.string.save_bill)
                isBill -> stringResource(R.string.save_bill_of, rupees(payable))
                else -> stringResource(R.string.save_of, rupees(payable))
            },
            action, enabled = preview != null,
        ) { if (preview != null && preview.unusual(paid)) asking = true else save(Reasons()) }
    }
    if (splitting) SplitPayment(rest, split, { splitting = false }) { split = it }
    if (asking && preview != null) UnusualSale(preview, paid, { asking = false }) { save(it) }
    ClearErrorOn(action, preview)
}
