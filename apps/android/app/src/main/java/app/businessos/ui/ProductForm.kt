package app.businessos.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import app.businessos.R
import uniffi.bos_core.BatchInput
import uniffi.bos_core.Choice
import uniffi.bos_core.ComboPart
import uniffi.bos_core.PackSettings
import uniffi.bos_core.Product
import uniffi.bos_core.ProductDetails
import uniffi.bos_core.StockLevel
import uniffi.bos_core.UnitRow
import uniffi.bos_core.parseNumber

private class ProductData(val taxes: List<Choice>, val old: ProductDetails?, val packs: PackSettings)

@Composable
fun ProductForm(id: String, open: ((String) -> Unit)? = null, onBack: () -> Unit) {
    val state by rememberLoad(id) {
        read { ProductData(taxCategories(), if (id == "new") null else productForm(id), packs()) }
    }
    val title = stringResource(if (id == "new") R.string.add_product else R.string.edit_product)
    when (val s = state) {
        is Load.Ready -> ProductFields(title, s.value, onBack, open)
        else -> FormScreen(title, onBack) { Loaded(s) {} }
    }
}

/** One more unit of a product as it is typed. */
private data class UnitText(val unit: String, val holds: String, val barcode: String, val price: String)

private val UnitsSaver = listSaver<List<UnitText>, String>(
    { l -> l.flatMap { listOf(it.unit, it.holds, it.barcode, it.price) } }, { l -> l.chunked(4).map { UnitText(it[0], it[1], it[2], it[3]) } },
)
private val PartsSaver = listSaver<List<ComboPart>, String>(
    { l -> l.flatMap { listOf(it.productId, it.name, it.unit, it.qtyE3.toString()) } }, { l -> l.chunked(4).map { ComboPart(it[0], it[1], it[2], it[3].toLong()) } },
)

@Composable
private fun ProductFields(title: String, data: ProductData, onBack: () -> Unit, open: ((String) -> Unit)?) {
    val app = LocalApp.current
    val action = rememberAction()
    val old = data.old?.product
    val medicines = data.packs.pharmacy == true || data.packs.ayurveda == true
    var newId by rememberSaveable { mutableStateOf("") }
    var name by rememberSaveable { mutableStateOf(old?.name ?: "") }
    var alt by rememberSaveable { mutableStateOf(old?.nameAlt ?: "") }
    var price by rememberSaveable { mutableStateOf(plain(old?.sellingPriceE4 ?: 0, 4)) }
    var includes by rememberSaveable { mutableStateOf(old?.priceIncludesTax ?: true) }
    var tax by rememberSaveable { mutableStateOf(old?.taxCategory ?: "GST5") }
    var mrp by rememberSaveable { mutableStateOf(plain(old?.mrpPaise ?: 0, 2)) }
    var pack by rememberSaveable { mutableStateOf(plain(old?.packBaseE3 ?: 1000, 3)) }
    var unit by rememberSaveable { mutableStateOf(old?.unit ?: "PCS") }
    var hsn by rememberSaveable { mutableStateOf(old?.hsn ?: "") }
    var barcode by rememberSaveable { mutableStateOf(old?.barcode ?: "") }
    var track by rememberSaveable { mutableStateOf(old?.trackStock ?: true) }
    // Medicines are kept by batch and expiry from the start.
    var tracking by rememberSaveable { mutableStateOf(old?.tracking ?: if (medicines) "expiry" else "none") }
    var stock by rememberSaveable { mutableStateOf("") }
    var cost by rememberSaveable { mutableStateOf(plain(old?.purchasePriceE4 ?: 0, 4)) }
    var low by rememberSaveable { mutableStateOf(plain(old?.lowStockE3 ?: 0, 3)) }
    var sku by rememberSaveable { mutableStateOf(old?.sku ?: "") }
    var category by rememberSaveable { mutableStateOf(old?.category ?: "") }
    var brand by rememberSaveable { mutableStateOf(old?.brand ?: "") }
    var maker by rememberSaveable { mutableStateOf(old?.manufacturer ?: "") }
    var about by rememberSaveable { mutableStateOf(old?.description ?: "") }
    var set by rememberSaveable { mutableStateOf(old?.isCombo ?: false) }
    var units by rememberSaveable(stateSaver = UnitsSaver) {
        mutableStateOf(data.old?.units.orEmpty().map { UnitText(it.unit, plain(it.baseQtyE3, 3), it.barcode, plain(it.sellingPriceE4 ?: 0, 4)) })
    }
    var parts by rememberSaveable(stateSaver = PartsSaver) { mutableStateOf(data.old?.parts.orEmpty()) }
    var batch by rememberSaveable { mutableStateOf("") }
    var made by rememberSaveable { mutableStateOf<String?>(null) }
    var expires by rememberSaveable { mutableStateOf<String?>(null) }
    var more by rememberSaveable { mutableStateOf(sku + category + brand + maker + about != "" || units.isNotEmpty() || set) }
    ClearErrorOn(action, name, price, includes, tax, mrp, hsn, barcode, stock, cost, low, tracking, units, parts, batch, expires, pack)
    var scanning by remember { mutableStateOf(false) }
    var removing by remember { mutableStateOf(false) }
    var levels by remember { mutableStateOf(false) }
    var picking by rememberSaveable { mutableStateOf(false) }
    if (picking) return ProductPicker(stringResource(R.string.add_part), { picking = false }) { p, _, _ ->
        if (parts.none { it.productId == p.id }) parts = parts + ComboPart(p.id, p.name, p.unit, 1000)
        picking = false
    }
    val byBatch = tracking == "batch" || tracking == "expiry"

    FormScreen(title, onBack, bottom = {
        BottomArea {
            ErrorBox(action.error)
            MainButton(stringResource(R.string.save), action) {
                action.run {
                    // The id is kept, so pressing Save again after a problem cannot make two products.
                    if (old == null && newId.isEmpty()) newId = app.read { newId() }
                    val opening = number(stock, 3, "quantity")
                    val kept = track && !set
                    val p = Product(
                        id = old?.id ?: newId, name = name, nameAlt = alt, barcode = barcode, hsn = hsn.trim(),
                        unit = unit, taxCategory = tax, trackStock = kept,
                        sellingPriceE4 = number(price, 4, "price"), priceIncludesTax = includes,
                        purchasePriceE4 = number(cost, 4, "price"),
                        mrpPaise = number(mrp, 2, "mrp").takeIf { it > 0 },
                        lowStockE3 = number(low, 3, "quantity"),
                        stockE3 = opening, stockValuePaise = 0, reservedE3 = 0,
                        tracking = if (kept) tracking else "none", sku = sku, category = category, brand = brand, manufacturer = maker,
                        description = about, packBaseE3 = number(pack, 3, "quantity"), isCombo = set, rack = old?.rack.orEmpty(),
                    )
                    val first = BatchInput(batch, made, expires, p.mrpPaise).takeIf { old == null && byBatch && kept && opening > 0 }
                    val rows = units.map {
                        UnitRow(it.unit, number(it.holds, 3, "quantity"), it.barcode, number(it.price, 4, "price").takeIf { n -> n > 0 })
                    }
                    app.write { saveProduct(ProductDetails(p, first, rows, if (set) parts else listOf())) }
                    onBack()
                }
            }
        }
    }) {
        Field(name, { name = it }, stringResource(R.string.product_name))
        Field(alt, { alt = it }, stringResource(R.string.second_name), help = stringResource(R.string.second_name_help))
        MoneyField(price, { price = it }, stringResource(R.string.selling_price))
        SwitchRow(stringResource(R.string.price_includes_gst), includes) { includes = it }
        PickField(stringResource(R.string.gst_rate), data.taxes, tax, stringResource(R.string.gst_rate_help)) { tax = it }
        PickField(stringResource(R.string.unit), unitChoices(unit), unit) { unit = it }
        MoneyField(mrp, { mrp = it }, stringResource(R.string.mrp_optional))
        if (mrp.isNotEmpty() && units.isNotEmpty()) Field(
            pack, { pack = it }, stringResource(R.string.mrp_is_for), type = KeyboardType.Decimal, suffix = unit, help = stringResource(R.string.mrp_is_for_help),
        )
        Field(hsn, { hsn = it }, stringResource(R.string.hsn_optional), type = KeyboardType.Number)
        Field(barcode, { barcode = it }, stringResource(R.string.barcode_optional), caps = KeyboardCapitalization.None,
            trailing = {
                IconButton({ scanning = true }) {
                    Icon(painterResource(R.drawable.ic_scan), stringResource(R.string.scan_barcode))
                }
            })
        if (!set) {
            Section(stringResource(R.string.stock))
            SwitchRow(stringResource(R.string.keep_stock), track, stringResource(R.string.keep_stock_help)) { track = it }
        }
        if (track && !set) {
            Chips(
                listOf(
                    "none" to stringResource(R.string.track_simple), "batch" to stringResource(R.string.track_batch),
                    "expiry" to stringResource(R.string.track_expiry), "serial" to stringResource(R.string.track_serial),
                ), tracking,
            ) { tracking = it }
            if (tracking == "expiry") Muted(stringResource(R.string.track_expiry_help))
            if (tracking == "serial") Muted(stringResource(R.string.track_serial_help))
            if (old == null && tracking != "serial") {
                Field(stock, { stock = it }, stringResource(R.string.opening_stock), type = KeyboardType.Decimal, suffix = unit)
                if (byBatch && stock.isNotEmpty()) {
                    Field(batch, { batch = it }, stringResource(R.string.batch_no), caps = KeyboardCapitalization.Characters)
                    DateField(stringResource(R.string.expiry), expires, canClear = true) { expires = it }
                    DateField(stringResource(R.string.made_on_date), made, canClear = true) { made = it }
                }
            } else if (old != null) {
                AmountRow(stringResource(R.string.in_stock), quantity(old.stockE3, old.unit))
                if (old.trackStock && open != null) {
                    SecondButton(stringResource(R.string.correct_stock)) { open("changestock/${old.id}") }
                    if (old.hasBatches) SecondButton(stringResource(R.string.batches)) { open("batches/${old.id}") }
                    SecondButton(stringResource(R.string.rack_and_levels)) { levels = true }
                }
            }
            Field(low, { low = it }, stringResource(R.string.low_stock_at), type = KeyboardType.Decimal, suffix = unit)
        }
        if (app.team.may("see_cost")) MoneyField(cost, { cost = it }, stringResource(R.string.purchase_price), help = stringResource(R.string.purchase_price_help))
        if (old != null && open != null) {
            if (medicines) SecondButton(stringResource(R.string.medicine_details)) { open("medicine/${old.id}") }
            Attachments("product", old.id)
        }
        if (!more) TextButton({ more = true }) { Text(stringResource(R.string.more_product_details)) }
        else {
            Section(stringResource(R.string.other_units))
            Muted(stringResource(R.string.other_units_help))
            units.forEachIndexed { i, u ->
                UnitFields(u, unit) { changed -> units = if (changed == null) units.filterIndexed { n, _ -> n != i } else units.toMutableList().also { it[i] = changed } }
            }
            TextButton({ units = units + UnitText(UNITS.first { c -> c.code != unit && units.none { it.unit == c.code } }.code, "", "", "") }) { Text(stringResource(R.string.add_unit)) }
            Section(stringResource(R.string.set_of_products))
            SwitchRow(stringResource(R.string.is_set), set, stringResource(R.string.is_set_help)) { set = it }
            if (set) {
                parts.forEachIndexed { i, part -> PartFields(part) { p -> parts = if (p == null) parts.filterIndexed { n, _ -> n != i } else parts.toMutableList().also { it[i] = p } } }
                SecondButton(stringResource(R.string.add_part)) { picking = true }
            }
            Section(stringResource(R.string.details))
            Field(category, { category = it }, stringResource(R.string.category))
            Field(brand, { brand = it }, stringResource(R.string.brand))
            Field(maker, { maker = it }, stringResource(R.string.maker))
            Field(sku, { sku = it }, stringResource(R.string.own_code), caps = KeyboardCapitalization.Characters)
            Field(about, { about = it }, stringResource(R.string.description), caps = KeyboardCapitalization.Sentences, lines = 4)
        }
        if (old != null) TextButton({ removing = true }) { Text(stringResource(R.string.remove_product)) }
        Muted(stringResource(R.string.ask_accountant))
    }
    if (scanning) Scanner({ scanning = false }) { barcode = it }
    if (levels && old != null) LevelDialog(old) { levels = false }
    if (removing && old != null) Ask(stringResource(R.string.remove_product), stringResource(R.string.remove), { removing = false }, no = stringResource(R.string.keep), onYes = {
        app.write { archiveProduct(old.id) }
        onBack()
    }) { Text(stringResource(R.string.remove_product_text)) }
}

@Composable
private fun UnitFields(u: UnitText, own: String, onChange: (UnitText?) -> Unit) = Panel {
    Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        PickField(stringResource(R.string.unit), unitChoices(u.unit), u.unit) { onChange(u.copy(unit = it)) }
        Field(u.holds, { onChange(u.copy(holds = it)) }, stringResource(R.string.unit_holds, u.unit), type = KeyboardType.Decimal, suffix = own)
        MoneyField(u.price, { onChange(u.copy(price = it)) }, stringResource(R.string.unit_price_optional))
        Field(u.barcode, { onChange(u.copy(barcode = it)) }, stringResource(R.string.barcode_optional), caps = KeyboardCapitalization.None)
        TextButton({ onChange(null) }) { Text(stringResource(R.string.remove)) }
    }
}

@Composable
private fun PartFields(p: ComboPart, onChange: (ComboPart?) -> Unit) {
    var qty by rememberSaveable(p.productId) { mutableStateOf(plain(p.qtyE3, 3)) }
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Field(qty, { v ->
            qty = v
            onChange(p.copy(qtyE3 = parseNumber(v, 3u) ?: 0))
        }, p.name, Modifier.weight(1f), KeyboardType.Decimal, suffix = p.unit)
        TextButton({ onChange(null) }) { Text(stringResource(R.string.remove)) }
    }
}

@Composable
private fun LevelDialog(p: Product, onClose: () -> Unit) {
    val app = LocalApp.current
    val state by rememberLoad(p.id) { read { stockLevel(p.id) } }
    val old = (state as? Load.Ready)?.value ?: return
    var min by rememberSaveable { mutableStateOf(plain(old.minE3, 3)) }
    var max by rememberSaveable { mutableStateOf(plain(old.maxE3 ?: 0, 3)) }
    var rack by rememberSaveable { mutableStateOf(old.rack) }
    Ask(stringResource(R.string.rack_and_levels), stringResource(R.string.save), onClose, min + max + rack, onYes = {
        val level = StockLevel(p.id, number(min, 3, "quantity"), number(max, 3, "quantity").takeIf { it > 0 }, rack)
        app.write { saveStockLevel(level) }
    }) {
        Muted(stringResource(R.string.levels_help))
        Field(rack, { rack = it }, stringResource(R.string.rack), caps = KeyboardCapitalization.Characters)
        Field(min, { min = it }, stringResource(R.string.smallest_stock), type = KeyboardType.Decimal, suffix = p.unit)
        Field(max, { max = it }, stringResource(R.string.largest_stock), type = KeyboardType.Decimal, suffix = p.unit)
    }
}
