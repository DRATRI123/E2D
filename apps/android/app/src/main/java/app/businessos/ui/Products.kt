package app.businessos.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import app.businessos.R
import uniffi.bos_core.BatchInput
import uniffi.bos_core.Choice
import uniffi.bos_core.CoreException
import uniffi.bos_core.Product
import uniffi.bos_core.ProductDetails
import uniffi.bos_core.StockChange
import uniffi.bos_core.StockReason
import uniffi.bos_core.parseNumber

/** Units with the official quantity codes used in GST returns. */
val UNITS = listOf(
    Choice("PCS", "Pieces (PCS)", "नग (PCS)"), Choice("BTL", "Bottles (BTL)", "बोतल (BTL)"),
    Choice("BOX", "Box (BOX)", "डिब्बा (BOX)"), Choice("PAC", "Packs (PAC)", "पैकेट (PAC)"),
    Choice("TBS", "Tablets (TBS)", "गोली (TBS)"), Choice("TUB", "Tubes (TUB)", "ट्यूब (TUB)"),
    Choice("KGS", "Kilogram (KGS)", "किलोग्राम (KGS)"), Choice("GMS", "Gram (GMS)", "ग्राम (GMS)"),
    Choice("LTR", "Litre (LTR)", "लीटर (LTR)"), Choice("MLT", "Millilitre (MLT)", "मिलीलीटर (MLT)"),
    Choice("MTR", "Metre (MTR)", "मीटर (MTR)"), Choice("SET", "Set (SET)", "सेट (SET)"),
    Choice("OTH", "Other (OTH)", "अन्य (OTH)"),
)

@Composable
fun ProductsScreen(open: (String) -> Unit) {
    var query by rememberSaveable { mutableStateOf("") }
    var scanning by remember { mutableStateOf(false) }
    val paged = rememberPaged<Product>(query) { last ->
        read { products(query, last?.let { listOf(it.name, it.id) }, PAGE.toUInt()) }
    }
    Screen(stringResource(R.string.tab_products), null, actions = {
        IconButton({ open("product/new") }) { Icon(Icons.Filled.Add, stringResource(R.string.add_product)) }
    }) { pad ->
        Column(Modifier.padding(pad)) {
            SearchField(query, { query = it }, Modifier.padding(horizontal = 16.dp)) { scanning = true }
            LazyColumn(contentPadding = PaddingValues(bottom = 88.dp)) {
                pagedRows(paged, empty = {
                    if (query.isEmpty()) EmptyBox(
                        R.drawable.ic_box, stringResource(R.string.no_products), stringResource(R.string.start_text),
                        stringResource(R.string.add_product) to { open("product/new") },
                    ) else NothingFound(query)
                }) { ProductRow(it) { open("product/${it.id}") } }
            }
        }
    }
    if (scanning) Scanner({ scanning = false }) { query = it }
}

@Composable
fun NothingFound(query: String) =
    EmptyBox(R.drawable.ic_scan, stringResource(R.string.nothing_found), stringResource(R.string.nothing_found_text, query))

@Composable
fun ProductRow(p: Product, chosen: Long = 0, onClick: () -> Unit) = ListRow(p.name, p.nameAlt, onClick) {
    Text(rupees(p.sellingPriceE4 / 100))
    when {
        chosen > 0 -> StatusChip(stringResource(R.string.in_bill, quantity(chosen, p.unit)), Tone.Good)
        !p.trackStock -> {}
        p.stockE3 <= 0 -> StatusChip(stringResource(R.string.out_of_stock), Tone.Bad)
        p.stockE3 <= p.lowStockE3 -> StatusChip(stringResource(R.string.low_with_count, quantity(p.stockE3, p.unit)), Tone.Warn)
        else -> Muted(quantity(p.stockE3, p.unit))
    }
    if (p.reservedE3 > 0) Muted(stringResource(R.string.reserved, quantity(p.reservedE3, p.unit)))
}

/** Shows a scaled number as typed text: 1990000 with 4 decimals is "199". */
fun plain(value: Long, decimals: Int): String {
    if (value == 0L) return ""
    val s = value.toString().padStart(decimals + 1, '0')
    return (s.dropLast(decimals) + "." + s.takeLast(decimals)).trimEnd('0').trimEnd('.')
}

/** Reads a number field; an empty one is zero and a wrong one names the field in the error. */
fun number(text: String, decimals: Int, field: String): Long =
    if (text.isBlank()) 0 else parseNumber(text, decimals.toUInt()) ?: throw CoreException.Failed("invalid", field)

@Composable
fun ProductForm(id: String, onBack: () -> Unit) {
    val state by rememberLoad(id) {
        read { taxCategories() to if (id == "new") null else product(id) }
    }
    val title = stringResource(if (id == "new") R.string.add_product else R.string.edit_product)
    when (val s = state) {
        is Load.Ready -> ProductFields(title, s.value.first, s.value.second, onBack)
        else -> FormScreen(title, onBack) { Loaded(s) {} }
    }
}

@Composable
private fun ProductFields(title: String, taxes: List<Choice>, old: Product?, onBack: () -> Unit) {
    val app = LocalApp.current
    val action = rememberAction()
    var newId by rememberSaveable { mutableStateOf("") }
    var name by rememberSaveable { mutableStateOf(old?.name ?: "") }
    var alt by rememberSaveable { mutableStateOf(old?.nameAlt ?: "") }
    var price by rememberSaveable { mutableStateOf(plain(old?.sellingPriceE4 ?: 0, 4)) }
    var includes by rememberSaveable { mutableStateOf(old?.priceIncludesTax ?: true) }
    var tax by rememberSaveable { mutableStateOf(old?.taxCategory ?: "GST5") }
    var mrp by rememberSaveable { mutableStateOf(plain(old?.mrpPaise ?: 0, 2)) }
    var unit by rememberSaveable { mutableStateOf(old?.unit ?: "PCS") }
    var hsn by rememberSaveable { mutableStateOf(old?.hsn ?: "") }
    var barcode by rememberSaveable { mutableStateOf(old?.barcode ?: "") }
    var track by rememberSaveable { mutableStateOf(old?.trackStock ?: true) }
    var stock by rememberSaveable { mutableStateOf("") }
    var cost by rememberSaveable { mutableStateOf(plain(old?.purchasePriceE4 ?: 0, 4)) }
    var low by rememberSaveable { mutableStateOf(plain(old?.lowStockE3 ?: 0, 3)) }
    ClearErrorOn(action, name, price, includes, tax, mrp, hsn, barcode, stock, cost, low)
    var scanning by remember { mutableStateOf(false) }
    var correcting by remember { mutableStateOf(false) }
    var removing by remember { mutableStateOf(false) }

    FormScreen(title, onBack, bottom = {
        BottomArea {
            ErrorBox(action.error)
            MainButton(stringResource(R.string.save), action) {
                action.run {
                    // The id is kept, so pressing Save again after a problem cannot make two products.
                    if (old == null && newId.isEmpty()) newId = app.read { newId() }
                    val p = Product(
                        id = old?.id ?: newId, name = name, nameAlt = alt, barcode = barcode, hsn = hsn.trim(),
                        unit = unit, taxCategory = tax, trackStock = track,
                        sellingPriceE4 = number(price, 4, "price"), priceIncludesTax = includes,
                        purchasePriceE4 = number(cost, 4, "price"),
                        mrpPaise = number(mrp, 2, "mrp").takeIf { it > 0 },
                        lowStockE3 = number(low, 3, "quantity"),
                        stockE3 = number(stock, 3, "quantity"), stockValuePaise = 0, reservedE3 = 0,
                    )
                    app.write { saveProduct(ProductDetails(p)) }
                    onBack()
                }
            }
        }
    }) {
        Field(name, { name = it }, stringResource(R.string.product_name))
        Field(alt, { alt = it }, stringResource(R.string.second_name), help = stringResource(R.string.second_name_help))
        MoneyField(price, { price = it }, stringResource(R.string.selling_price))
        SwitchRow(stringResource(R.string.price_includes_gst), includes) { includes = it }
        PickField(stringResource(R.string.gst_rate), taxes, tax, stringResource(R.string.gst_rate_help)) { tax = it }
        PickField(stringResource(R.string.unit), UNITS, unit) { unit = it }
        MoneyField(mrp, { mrp = it }, stringResource(R.string.mrp_optional))
        Field(hsn, { hsn = it }, stringResource(R.string.hsn_optional), type = KeyboardType.Number)
        Field(barcode, { barcode = it }, stringResource(R.string.barcode_optional), caps = KeyboardCapitalization.None,
            trailing = {
                IconButton({ scanning = true }) {
                    Icon(painterResource(R.drawable.ic_scan), stringResource(R.string.scan_barcode))
                }
            })
        Section(stringResource(R.string.stock))
        SwitchRow(stringResource(R.string.keep_stock), track, stringResource(R.string.keep_stock_help)) { track = it }
        if (track) {
            if (old == null) Field(stock, { stock = it }, stringResource(R.string.opening_stock), type = KeyboardType.Decimal, suffix = unit)
            else {
                AmountRow(stringResource(R.string.in_stock), quantity(old.stockE3, old.unit))
                if (old.trackStock) SecondButton(stringResource(R.string.correct_stock)) { correcting = true }
            }
            Field(low, { low = it }, stringResource(R.string.low_stock_at), type = KeyboardType.Decimal, suffix = unit)
        }
        MoneyField(cost, { cost = it }, stringResource(R.string.purchase_price), help = stringResource(R.string.purchase_price_help))
        if (old != null) TextButton({ removing = true }) { Text(stringResource(R.string.remove_product)) }
        Muted(stringResource(R.string.ask_accountant))
    }
    if (scanning) Scanner({ scanning = false }) { barcode = it }
    if (correcting && old != null) CorrectStock(old) { correcting = false }
    if (removing && old != null) AlertDialog(
        onDismissRequest = { removing = false },
        title = { Text(stringResource(R.string.remove_product)) },
        text = { Text(stringResource(R.string.remove_product_text)) },
        confirmButton = {
            TextButton({
                removing = false
                action.run {
                    app.write { archiveProduct(old.id) }
                    onBack()
                }
            }) { Text(stringResource(R.string.remove)) }
        },
        dismissButton = { TextButton({ removing = false }) { Text(stringResource(R.string.keep)) } },
    )
}

@Composable
private fun CorrectStock(p: Product, onClose: () -> Unit) {
    val app = LocalApp.current
    val action = rememberAction()
    var add by remember { mutableStateOf(true) }
    var qty by remember { mutableStateOf("") }
    var reason by remember { mutableStateOf("") }
    AlertDialog(
        onDismissRequest = onClose,
        title = { Text(stringResource(R.string.correct_stock)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(stringResource(R.string.now_in_stock, quantity(p.stockE3, p.unit)))
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    FilterChip(add, { add = true }, { Text(stringResource(R.string.stock_add)) })
                    FilterChip(!add, { add = false }, { Text(stringResource(R.string.stock_less)) })
                }
                Field(qty, { qty = it }, stringResource(R.string.quantity), type = KeyboardType.Decimal, suffix = p.unit)
                Field(reason, { reason = it }, stringResource(R.string.reason), caps = KeyboardCapitalization.Sentences,
                    help = stringResource(R.string.reason_stock_help))
                ErrorBox(action.error)
            }
        },
        confirmButton = {
            TextButton({
                action.run {
                    val n = number(qty, 3, "quantity")
                    app.write { changeStock(StockChange(p.id, if (add) n else -n, StockReason.CORRECTION, reason, null, BatchInput(), listOf())) }
                    onClose()
                }
            }, enabled = !action.busy) { Text(stringResource(R.string.save)) }
        },
        dismissButton = { TextButton(onClose) { Text(stringResource(R.string.close)) } },
    )
    ClearErrorOn(action, qty, reason, add)
}
