package app.businessos.ui

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Edit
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
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import app.businessos.R
import kotlinx.coroutines.launch
import uniffi.bos_core.Coupon
import uniffi.bos_core.ListPrice
import uniffi.bos_core.PriceList
import uniffi.bos_core.Product
import uniffi.bos_core.Scheme
import uniffi.bos_core.formatPercent
import uniffi.bos_core.formatQuantity

@Composable
fun PricesScreen(onBack: () -> Unit, open: (String) -> Unit) {
    val app = LocalApp.current
    val state by rememberLoad { read { Triple(priceLists(), schemes().size, coupons().size) } }
    var adding by remember { mutableStateOf(false) }
    Screen(stringResource(R.string.prices_and_offers), onBack) { pad ->
        LazyColumn(Modifier.padding(pad)) {
            item {
                Loaded(state) { (lists, schemes, coupons) ->
                    Column {
                        Column(Modifier.padding(horizontal = 16.dp)) {
                            Section(stringResource(R.string.price_lists))
                            Muted(stringResource(R.string.price_lists_help))
                        }
                        for (l in lists) ListRow(l.name, validity(l.validFrom, l.validTo), { open("pricelist/${l.id}") }) {
                            if (l.percentOffBp > 0) Text("− " + stringResource(R.string.percent, formatPercent(l.percentOffBp)))
                            if (l.usual) StatusChip(stringResource(R.string.for_everyone), Tone.Good)
                        }
                        SecondButton(stringResource(R.string.add_price_list), Modifier.padding(16.dp)) { adding = true }
                        MenuRow(stringResource(R.string.schemes), stringResource(R.string.schemes_help) + if (schemes > 0) " ($schemes)" else "") { open("schemes") }
                        MenuRow(stringResource(R.string.coupons), stringResource(R.string.coupons_help) + if (coupons > 0) " ($coupons)" else "") { open("coupons") }
                    }
                }
            }
        }
    }
    if (adding) PriceListDialog(PriceList("", "", 0, null, null, false), { adding = false }) { l ->
        val id = app.write { newId().also { savePriceList(l.copy(id = it)) } }
        open("pricelist/$id")
    }
}

@Composable
private fun validity(from: String?, to: String?): String =
    if (from == null && to == null) "" else (from?.let(::day) ?: "…") + " – " + (to?.let(::day) ?: "…")

@Composable
private fun PriceListDialog(old: PriceList, onClose: () -> Unit, onSave: suspend (PriceList) -> Unit) {
    var name by rememberSaveable { mutableStateOf(old.name) }
    var off by rememberSaveable { mutableStateOf(plain(old.percentOffBp, 2)) }
    var from by rememberSaveable { mutableStateOf(old.validFrom) }
    var to by rememberSaveable { mutableStateOf(old.validTo) }
    var usual by rememberSaveable { mutableStateOf(old.usual) }
    Ask(stringResource(R.string.price_list), stringResource(R.string.save), onClose, name + off + from + to, onYes = {
        onSave(old.copy(name = name, percentOffBp = number(off, 2, "discount"), validFrom = from, validTo = to, usual = usual))
    }) {
        Field(name, { name = it }, stringResource(R.string.name))
        Field(off, { off = it }, stringResource(R.string.percent_off_all), type = KeyboardType.Decimal, suffix = "%", help = stringResource(R.string.percent_off_help))
        DateField(stringResource(R.string.from), from, canClear = true) { from = it }
        DateField(stringResource(R.string.to), to, canClear = true) { to = it }
        SwitchRow(stringResource(R.string.for_everyone), usual, stringResource(R.string.for_everyone_help)) { usual = it }
    }
}

@Composable
fun PriceListScreen(id: String, onBack: () -> Unit) {
    val app = LocalApp.current
    val state by rememberLoad(id) { read { priceLists().find { it.id == id } to listPrices(id) } }
    var editing by remember { mutableStateOf(false) }
    var removing by remember { mutableStateOf(false) }
    var picking by rememberSaveable { mutableStateOf(false) }
    var product by remember { mutableStateOf<Product?>(null) }
    if (picking) return ProductPicker(stringResource(R.string.add_price), { picking = false }) { p, _, _ ->
        product = p
        picking = false
    }
    val list = (state as? Load.Ready)?.value?.first
    Screen(list?.name ?: stringResource(R.string.price_list), onBack, actions = {
        IconButton({ picking = true }) { Icon(Icons.Filled.Add, stringResource(R.string.add_price)) }
        IconButton({ editing = true }) { Icon(Icons.Filled.Edit, stringResource(R.string.edit)) }
    }) { pad ->
        LazyColumn(Modifier.padding(pad)) {
            val rows = (state as? Load.Ready)?.value?.second.orEmpty().groupBy { it.productId }.values.toList()
            item {
                Loaded(state) {
                    Column(Modifier.padding(16.dp)) {
                        if (list != null && list.percentOffBp > 0) Text(stringResource(R.string.percent_off_note, formatPercent(list.percentOffBp)))
                        Muted(stringResource(R.string.list_prices_help))
                    }
                }
            }
            items(rows, key = { it.first().productId }) { prices ->
                val p = prices.first()
                val scope = rememberCoroutineScope()
                ListRow(p.name, prices.filter { it.minQtyE3 > 0 }.map { stringResource(R.string.from_quantity, quantity(it.minQtyE3, p.unit), price(it.priceE4)) }.joinToString("\n"), {
                    scope.launch { product = app.read { product(p.productId) } }
                }) { prices.find { it.minQtyE3 == 0L }?.let { Text(price(it.priceE4)) } }
            }
            item { TextButton({ removing = true }) { Text(stringResource(R.string.remove_price_list)) } }
        }
    }
    if (editing && list != null) PriceListDialog(list, { editing = false }) { l -> app.write { savePriceList(l) } }
    if (removing) Ask(stringResource(R.string.remove_price_list), stringResource(R.string.remove), { removing = false }, no = stringResource(R.string.keep), onYes = {
        app.write { archivePriceList(id) }
        onBack()
    }) { Text(stringResource(R.string.remove_price_list_text)) }
    product?.let { p -> ProductPrices(id, p, (state as? Load.Ready)?.value?.second.orEmpty().filter { it.productId == p.id }) { product = null } }
}

/** The price of one product in a list, and lower prices from larger quantities on. */
@Composable
private fun ProductPrices(list: String, p: Product, old: List<ListPrice>, onClose: () -> Unit) {
    val app = LocalApp.current
    var rows by remember {
        mutableStateOf(old.map { plain(it.minQtyE3, 3) to plain(it.priceE4, 4) }.ifEmpty { listOf("" to "") })
    }
    Ask(p.name, stringResource(R.string.save), onClose, rows, onYes = {
        val prices = rows.filter { it.second.isNotBlank() }.map { ListPrice(p.id, p.name, p.unit, number(it.first, 3, "quantity"), number(it.second, 4, "price")) }
        app.write { setListPrices(list, p.id, prices) }
    }) {
        Muted(stringResource(R.string.usual_price, price(p.sellingPriceE4)))
        rows.forEachIndexed { i, (from, amount) ->
            if (i > 0 || from.isNotEmpty()) Field(from, { v -> rows = rows.toMutableList().also { it[i] = v to amount } }, stringResource(R.string.from_this_quantity), type = KeyboardType.Decimal, suffix = p.unit)
            MoneyField(amount, { v -> rows = rows.toMutableList().also { it[i] = from to v } }, stringResource(R.string.price))
        }
        TextButton({ rows = rows + ("" to "") }) { Text(stringResource(R.string.add_quantity_price)) }
    }
}

@Composable
fun SchemesScreen(onBack: () -> Unit) {
    val app = LocalApp.current
    val state by rememberLoad { read { schemes() } }
    var picking by rememberSaveable { mutableStateOf(false) }
    var editing by remember { mutableStateOf<Scheme?>(null) }
    if (picking) return ProductPicker(stringResource(R.string.add_scheme), { picking = false }) { p, _, _ ->
        editing = Scheme("", p.id, p.name, p.unit, 10_000, 1000, null, null)
        picking = false
    }
    Screen(stringResource(R.string.schemes), onBack, actions = {
        IconButton({ picking = true }) { Icon(Icons.Filled.Add, stringResource(R.string.add_scheme)) }
    }) { pad ->
        LazyColumn(Modifier.padding(pad)) {
            val rows = (state as? Load.Ready)?.value
            if (rows.isNullOrEmpty()) item {
                Loaded(state) { EmptyBox(R.drawable.ic_box, stringResource(R.string.nothing_here), stringResource(R.string.schemes_help), stringResource(R.string.add_scheme) to { picking = true }) }
            } else items(rows, key = { it.id }) { s ->
                ListRow(s.productName, validity(s.validFrom, s.validTo), { editing = s }) {
                    Text(stringResource(R.string.buy_get, formatQuantity(s.buyQtyE3), formatQuantity(s.freeQtyE3)))
                }
            }
        }
    }
    editing?.let { s ->
        var buy by rememberSaveable { mutableStateOf(plain(s.buyQtyE3, 3)) }
        var free by rememberSaveable { mutableStateOf(plain(s.freeQtyE3, 3)) }
        var from by rememberSaveable { mutableStateOf(s.validFrom) }
        var to by rememberSaveable { mutableStateOf(s.validTo) }
        Ask(s.productName, stringResource(R.string.save), { editing = null }, buy + free + from + to, onYes = {
            val new = s.copy(buyQtyE3 = number(buy, 3, "quantity"), freeQtyE3 = number(free, 3, "quantity"), validFrom = from, validTo = to)
            app.write { saveScheme(if (new.id.isEmpty()) new.copy(id = newId()) else new) }
        }) {
            Field(buy, { buy = it }, stringResource(R.string.who_buys), type = KeyboardType.Decimal, suffix = s.unit)
            Field(free, { free = it }, stringResource(R.string.gets_free), type = KeyboardType.Decimal, suffix = s.unit)
            DateField(stringResource(R.string.from), from, canClear = true) { from = it }
            DateField(stringResource(R.string.to), to, canClear = true) { to = it }
            if (s.id.isNotEmpty()) RemoveButton({ editing = null }) { app.write { archiveScheme(s.id) } }
        }
    }
}

@Composable
private fun RemoveButton(onDone: () -> Unit, remove: suspend () -> Unit) {
    val action = rememberAction()
    TextButton({
        action.run {
            remove()
            onDone()
        }
    }) { Text(stringResource(R.string.remove)) }
    ErrorBox(action.error)
}

@Composable
fun CouponsScreen(onBack: () -> Unit) {
    val app = LocalApp.current
    val state by rememberLoad { read { coupons() } }
    var editing by remember { mutableStateOf<Coupon?>(null) }
    val new = Coupon("", "", null, null, 0, null, null, null, 0)
    Screen(stringResource(R.string.coupons), onBack, actions = {
        IconButton({ editing = new }) { Icon(Icons.Filled.Add, stringResource(R.string.add_coupon)) }
    }) { pad ->
        LazyColumn(Modifier.padding(pad)) {
            val rows = (state as? Load.Ready)?.value
            if (rows.isNullOrEmpty()) item {
                Loaded(state) { EmptyBox(R.drawable.ic_bill, stringResource(R.string.nothing_here), stringResource(R.string.coupons_help), stringResource(R.string.add_coupon) to { editing = new }) }
            } else items(rows, key = { it.id }) { c ->
                ListRow(c.code, listOf(validity(c.validFrom, c.validTo), stringResource(R.string.times_used, c.uses)).filter { it.isNotEmpty() }.joinToString("\n"), { editing = c }) {
                    Text(c.percentBp?.let { stringResource(R.string.percent, formatPercent(it)) } ?: rupees(c.amountPaise ?: 0))
                }
            }
        }
    }
    editing?.let { c -> CouponDialog(c) { editing = null } }
}

@Composable
private fun CouponDialog(c: Coupon, onClose: () -> Unit) {
    val app = LocalApp.current
    var code by rememberSaveable { mutableStateOf(c.code) }
    var percent by rememberSaveable { mutableStateOf(c.amountPaise == null) }
    var amount by rememberSaveable { mutableStateOf(plain(c.percentBp ?: c.amountPaise ?: 0, 2)) }
    var least by rememberSaveable { mutableStateOf(plain(c.minBillPaise, 2)) }
    var uses by rememberSaveable { mutableStateOf(c.maxUses?.toString() ?: "") }
    var from by rememberSaveable { mutableStateOf(c.validFrom) }
    var to by rememberSaveable { mutableStateOf(c.validTo) }
    Ask(stringResource(R.string.coupon), stringResource(R.string.save), onClose, code + amount + least + uses + from + to, onYes = {
        val n = number(amount, 2, "discount")
        val new = Coupon(c.id, code, n.takeIf { percent }, n.takeIf { !percent }, number(least, 2, "amount"), from, to, uses.toLongOrNull(), c.uses)
        app.write { saveCoupon(if (new.id.isEmpty()) new.copy(id = newId()) else new) }
    }) {
        Field(code, { code = it.uppercase() }, stringResource(R.string.coupon_code), caps = KeyboardCapitalization.Characters)
        DiscountFields(amount, percent, { amount = it }) { percent = it }
        MoneyField(least, { least = it }, stringResource(R.string.smallest_bill))
        Field(uses, { uses = it.filter(Char::isDigit).take(6) }, stringResource(R.string.most_uses), type = KeyboardType.Number)
        DateField(stringResource(R.string.from), from, canClear = true) { from = it }
        DateField(stringResource(R.string.to), to, canClear = true) { to = it }
        if (c.id.isNotEmpty()) RemoveButton(onClose) { app.write { archiveCoupon(c.id) } }
    }
}
