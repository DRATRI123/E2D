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
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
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
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import app.businessos.CartLine
import app.businessos.R
import kotlinx.coroutines.launch
import uniffi.bos_core.BillPreview
import uniffi.bos_core.Payment

private enum class Pick { Nothing, Customer, Items, Discount }

@Composable
fun NewBillScreen(onBack: () -> Unit, onSaved: (String) -> Unit) {
    val app = LocalApp.current
    val cart = app.cart
    val scope = rememberCoroutineScope()
    var pick by rememberSaveable { mutableStateOf(Pick.Nothing) }
    var editing by rememberSaveable { mutableStateOf<Int?>(null) }
    var clearing by remember { mutableStateOf(false) }
    val lines = cart.lines.toList()
    // The core works out every amount shown here; the screen adds nothing up itself.
    val preview by rememberLoad(lines, cart.party, cart.discount) {
        if (lines.isEmpty()) null else read { previewBill(cart.preview()) }
    }

    when (pick) {
        Pick.Customer -> return CustomerPicker({ pick = Pick.Nothing }) {
            cart.choose(it)
            pick = Pick.Nothing
        }
        Pick.Items -> return ItemPicker { pick = Pick.Nothing }
        else -> {}
    }
    Screen(stringResource(R.string.new_bill), onBack, actions = {
        if (lines.isNotEmpty()) TextButton({ clearing = true }) { Text(stringResource(R.string.clear)) }
    }, bottom = { if (lines.isNotEmpty()) SaveArea(preview, onSaved) }) { pad ->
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
            itemsIndexed(lines, key = { _, l -> l.product.id }) { i, line ->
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
                item { Loaded(preview) { p -> if (p != null) TotalsPanel(p) } }
            }
        }
    }
    editing?.let { i ->
        val line = lines.getOrNull(i)
        if (line == null) editing = null else LineEditor(line, { editing = null }) { cart.change(i, it) }
    }
    if (pick == Pick.Discount) BillDiscount(cart.discount, { pick = Pick.Nothing }) { cart.giveDiscount(it) }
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
    Column(Modifier.padding(start = 16.dp, top = 12.dp, end = 8.dp, bottom = 4.dp)) {
        AmountRow(line.product.name, total?.let(::rupees) ?: "…")
        Row(Modifier.fillMaxWidth(), Arrangement.SpaceBetween, Alignment.CenterVertically) {
            Muted("${quantity(line.qty, line.product.unit)} × ${price(line.price)}", Modifier.weight(1f))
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
private fun TotalsPanel(p: BillPreview) = Panel {
    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
        TotalsRows(p.totals)
        // SPEC: always say why this tax was chosen.
        Muted(stringResource(reasonText(p.reason)))
    }
}

private fun reasonText(code: String): Int = when (code) {
    "same_state" -> R.string.why_same_state
    "other_state" -> R.string.why_other_state
    "at_shop" -> R.string.why_at_shop
    "not_registered" -> R.string.why_not_registered
    "composition_scheme" -> R.string.why_composition
    else -> R.string.why_exempt
}

/** Payment choice, the oversell question and the Save button. */
@Composable
private fun SaveArea(state: Load<BillPreview?>, onSaved: (String) -> Unit) {
    val app = LocalApp.current
    val cart = app.cart
    val action = rememberAction()
    val preview = (state as? Load.Ready)?.value
    val known = cart.party != null
    // A walk-in buyer normally pays now; a known customer may pay later.
    var method by rememberSaveable(known) { mutableStateOf(if (known) null else Method.Cash) }
    var paymentId by rememberSaveable { mutableStateOf("") }
    var asking by remember { mutableStateOf(false) }
    val payable = preview?.totals?.payable ?: 0

    fun save(oversell: String?) = action.run {
        if (paymentId.isEmpty()) paymentId = app.read { newId() }
        val paid = method?.takeIf { payable > 0 }?.let { Payment(paymentId, it.code, payable, "") }
        val bill = cart.toBill(paid, oversell)
        val saved = app.write { finalizeBill(bill) }
        cart.clear()
        onSaved(saved.row.id)
    }
    BottomArea {
        ErrorBox(action.error)
        MethodChips(method, allowLater = true) { method = it }
        MainButton(
            if (preview == null) stringResource(R.string.save_bill) else stringResource(R.string.save_bill_of, rupees(payable)),
            action, enabled = preview != null,
        ) { if (preview != null && preview.short.isNotEmpty()) asking = true else save(null) }
    }
    if (asking && preview != null) {
        var reason by rememberSaveable { mutableStateOf("") }
        AlertDialog(
            onDismissRequest = { asking = false },
            title = { Text(stringResource(R.string.not_enough_title)) },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text(stringResource(R.string.not_enough_text, preview.short.joinToString()))
                    Field(reason, { reason = it }, stringResource(R.string.reason), caps = KeyboardCapitalization.Sentences)
                }
            },
            confirmButton = {
                TextButton({
                    asking = false
                    save(reason)
                }, enabled = reason.isNotBlank()) { Text(stringResource(R.string.sell_anyway)) }
            },
            dismissButton = { TextButton({ asking = false }) { Text(stringResource(R.string.back)) } },
        )
    }
    LaunchedEffect(preview) { action.error = null }
}
