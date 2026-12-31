package app.businessos.ui

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import app.businessos.R
import app.businessos.device.Scanner
import uniffi.bos_core.Choice
import uniffi.bos_core.CoreException
import uniffi.bos_core.Product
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

/** The list, and the word of an imported product if it is not in the list. */
fun unitChoices(own: String) = if (own.isEmpty() || UNITS.any { it.code == own }) UNITS else listOf(Choice(own, own, own)) + UNITS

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
