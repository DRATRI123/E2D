package app.businessos.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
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
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import app.businessos.CartLine
import app.businessos.R
import app.businessos.device.Scanner
import kotlinx.coroutines.launch
import uniffi.bos_core.CoreException
import uniffi.bos_core.Discount
import uniffi.bos_core.Party
import uniffi.bos_core.Product

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun MethodChips(selected: Method?, allowLater: Boolean = false, more: @Composable () -> Unit = {}, onPick: (Method?) -> Unit) {
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        for (m in Method.entries) FilterChip(selected == m, { onPick(m) }, { Text(stringResource(m.label)) })
        if (allowLater) FilterChip(selected == null, { onPick(null) }, { Text(stringResource(R.string.not_paid_yet)) })
        more()
    }
}

@Composable
fun CustomerPicker(onBack: () -> Unit, onPick: suspend (Party?) -> Unit) {
    val scope = rememberCoroutineScope()
    var query by rememberSaveable { mutableStateOf("") }
    var adding by rememberSaveable { mutableStateOf(false) }
    val pick: (Party?) -> Unit = { scope.launch { onPick(it) } }
    BackHandler { if (adding) adding = false else onBack() }
    if (adding) return PartyFields(stringResource(R.string.add_customer), null, query, { adding = false }) { onPick(it) }
    val paged = partyPages(query)
    Screen(stringResource(R.string.customer), onBack, actions = {
        IconButton({ adding = true }) { Icon(Icons.Filled.Add, stringResource(R.string.add_customer)) }
    }) { pad ->
        Column(Modifier.padding(pad).imePadding()) {
            SearchField(query, { query = it }, Modifier.padding(horizontal = 16.dp))
            LazyColumn {
                if (query.isEmpty()) item(key = "walk-in") {
                    MenuRow(stringResource(R.string.walk_in), stringResource(R.string.walk_in_help)) { pick(null) }
                }
                pagedRows(paged, empty = {
                    EmptyBox(
                        R.drawable.ic_people,
                        stringResource(if (query.isEmpty()) R.string.no_customers else R.string.nothing_found),
                        stringResource(R.string.no_customers_text), stringResource(R.string.add_customer) to { adding = true },
                    )
                }) { PartyRow(it) { pick(it) } }
            }
        }
    }
}

/** Every tap adds one, and the list stays open: fast for many items. */
@Composable
fun ItemPicker(onDone: () -> Unit) {
    val app = LocalApp.current
    val scope = rememberCoroutineScope()
    var query by rememberSaveable { mutableStateOf("") }
    var scanning by remember { mutableStateOf(false) }
    var adding by rememberSaveable { mutableStateOf(false) }
    BackHandler { if (adding) adding = false else onDone() }
    if (adding) return ProductForm("new") { adding = false }
    val paged = rememberPaged<Product>(query) { last ->
        read { products(query, last?.let { listOf(it.name, it.id) }, PAGE.toUInt()) }
    }
    val count = app.cart.lines.size
    Screen(stringResource(R.string.add_items), onDone, actions = {
        IconButton({ adding = true }) { Icon(Icons.Filled.Add, stringResource(R.string.add_product)) }
    }, bottom = {
        BottomArea {
            Button(onDone, Modifier.fillMaxWidth()) {
                Text(stringResource(R.string.done) + " · " + pluralStringResource(R.plurals.items, count, count))
            }
        }
    }) { pad ->
        Column(Modifier.padding(pad)) {
            SearchField(query, { query = it }, Modifier.padding(horizontal = 16.dp)) { scanning = true }
            LazyColumn {
                pagedRows(paged, empty = {
                    EmptyBox(
                        R.drawable.ic_box,
                        stringResource(if (query.isEmpty()) R.string.no_products else R.string.nothing_found),
                        stringResource(R.string.start_text), stringResource(R.string.add_product) to { adding = true },
                    )
                }) { p ->
                    val chosen = app.cart.lines.filter { it.product.id == p.id && it.unit == p.unit }.sumOf { it.qty }
                    ProductRow(p, chosen) { scope.launch { app.cart.add(p) } }
                }
            }
        }
    }
    if (scanning) Scanner({ scanning = false }) { code ->
        scope.launch {
            if (!app.cart.scan(code)) query = code
        }
    }
}

fun discountText(d: Discount) = when (d) {
    is Discount.None -> ""
    is Discount.Amount -> plain(d.v1, 2)
    is Discount.Percent -> plain(d.v1, 2)
}

fun toDiscount(text: String, percent: Boolean): Discount {
    val n = number(text, 2, "amount")
    return when {
        n == 0L -> Discount.None
        percent -> Discount.Percent(n)
        else -> Discount.Amount(n)
    }
}

@Composable
fun DiscountFields(text: String, percent: Boolean, onText: (String) -> Unit, onPercent: (Boolean) -> Unit) {
    Field(text, onText, stringResource(R.string.discount), type = KeyboardType.Decimal)
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        FilterChip(percent, { onPercent(true) }, { Text(stringResource(R.string.in_percent)) })
        FilterChip(!percent, { onPercent(false) }, { Text(stringResource(R.string.in_rupees)) })
    }
}

@Composable
fun LineEditor(line: CartLine, onClose: () -> Unit, onSave: suspend (CartLine?) -> Unit) {
    val app = LocalApp.current
    val action = rememberAction()
    val choices by rememberLoad(line.product.id) {
        read { LineChoices(units(line.product.id), if (line.product.hasBatches) batches(line.product.id, false) else listOf(), if (line.product.tracking == "serial") serials(line.product.id) else listOf()) }
    }
    val known = (choices as? Load.Ready)?.value
    var unit by rememberSaveable { mutableStateOf(line.unit) }
    var batch by rememberSaveable { mutableStateOf(line.batch) }
    var serials by rememberSaveable { mutableStateOf(line.serials) }
    var qty by rememberSaveable { mutableStateOf(plain(line.qty, 3)) }
    var free by rememberSaveable { mutableStateOf(plain(line.free, 3)) }
    var price by rememberSaveable { mutableStateOf(plain(line.price, 4)) }
    var includes by rememberSaveable { mutableStateOf(line.includesTax) }
    var percent by rememberSaveable { mutableStateOf(line.discount !is Discount.Amount) }
    var discount by rememberSaveable { mutableStateOf(discountText(line.discount)) }
    AlertDialog(
        onDismissRequest = onClose,
        title = { Text(line.product.name) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), Arrangement.spacedBy(8.dp)) {
                Field(qty, { qty = it }, stringResource(R.string.quantity), type = KeyboardType.Decimal, suffix = unit)
                if (!known?.units.isNullOrEmpty()) UnitChips(line.product.unit, known.units, unit) { u ->
                    unit = u
                    // The usual price of the other unit; the price list is asked again when saving.
                    action.run { price = plain(app.read { offer(line.product.id, u, 1000, app.cart.party?.id) }.unitPriceE4, 4) }
                }
                if (line.list.isNotEmpty() && !line.own) Muted(stringResource(R.string.price_from_list, line.list))
                MoneyField(price, { price = it }, stringResource(R.string.price))
                SwitchRow(stringResource(R.string.price_includes_gst), includes) { includes = it }
                DiscountFields(discount, percent, { discount = it }) { percent = it }
                Field(free, { free = it }, stringResource(R.string.free_quantity), type = KeyboardType.Decimal, suffix = unit)
                if (known != null && known.batches.isNotEmpty()) BatchChips(known.batches, batch) { batch = it }
                if (known != null && line.product.tracking == "serial") SerialChips(known.serials + line.serials.filter { it !in known.serials }, serials) {
                    serials = it
                    if (it.isNotEmpty()) qty = it.size.toString()
                }
                ErrorBox(action.error)
                TextButton({
                    action.run {
                        onSave(null)
                        onClose()
                    }
                }) { Text(stringResource(R.string.remove_item)) }
            }
        },
        confirmButton = {
            TextButton({
                action.run {
                    val n = number(qty, 3, "quantity")
                    if (n <= 0) throw CoreException.Failed("bad_quantity", "")
                    val p = number(price, 4, "price")
                    val f = number(free, 3, "quantity")
                    val usual = app.read { offer(line.product.id, unit, 1000, app.cart.party?.id) }.unitPriceE4
                    onSave(line.copy(
                        qty = n, free = f, price = p, includesTax = includes, discount = toDiscount(discount, percent),
                        unit = unit, batch = batch, serials = serials,
                        own = line.own || f != line.free || p != if (unit == line.unit) line.price else usual,
                    ))
                    onClose()
                }
            }) { Text(stringResource(R.string.done)) }
        },
        dismissButton = { TextButton(onClose) { Text(stringResource(R.string.close)) } },
    )
}

@Composable
fun BillDiscount(old: Discount, onClose: () -> Unit, onSave: suspend (Discount) -> Unit) {
    val action = rememberAction()
    var percent by rememberSaveable { mutableStateOf(old !is Discount.Amount) }
    var text by rememberSaveable { mutableStateOf(discountText(old)) }
    AlertDialog(
        onDismissRequest = onClose,
        title = { Text(stringResource(R.string.bill_discount)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                DiscountFields(text, percent, { text = it }) { percent = it }
                ErrorBox(action.error)
            }
        },
        confirmButton = {
            TextButton({
                action.run {
                    onSave(toDiscount(text, percent))
                    onClose()
                }
            }) { Text(stringResource(R.string.done)) }
        },
        dismissButton = { TextButton(onClose) { Text(stringResource(R.string.close)) } },
    )
}
