package app.businessos.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import app.businessos.R
import app.businessos.device.device
import app.businessos.device.language
import uniffi.bos_core.LabelCount
import uniffi.bos_core.LabelPaper
import uniffi.bos_core.Product
import uniffi.bos_core.ScaleSettings

private class Wanted(val product: Product, val count: String)

private val PAPERS = listOf(
    LabelPaper.SHEET65 to R.string.labels_65, LabelPaper.SHEET40 to R.string.labels_40, LabelPaper.SHEET24 to R.string.labels_24,
    LabelPaper.ROLL50 to R.string.labels_roll50, LabelPaper.ROLL38 to R.string.labels_roll38,
)

/** Price labels with a barcode, for a sheet of stickers or a label roll. */
@Composable
fun LabelsScreen(onBack: () -> Unit, open: (String) -> Unit) {
    val app = LocalApp.current
    val context = device()
    val lang = language()
    val action = rememberAction()
    val rows = remember { mutableStateListOf<Wanted>() }
    var paper by rememberSaveable { mutableStateOf(LabelPaper.SHEET65) }
    var skip by rememberSaveable { mutableStateOf("") }
    var picking by rememberSaveable { mutableStateOf(false) }
    if (picking) return ProductPicker(stringResource(R.string.price_labels), { picking = false }) { p, _, _ ->
        if (rows.none { it.product.id == p.id }) rows.add(Wanted(p, if (p.stockE3 in 1000..200_000) (p.stockE3 / 1000).toString() else "1"))
        picking = false
    }
    val title = stringResource(R.string.price_labels)
    ClearErrorOn(action, rows.toList(), paper, skip)
    FormScreen(title, onBack, bottom = {
        BottomArea {
            ErrorBox(action.error)
            MainButton(stringResource(R.string.make_labels), action, enabled = rows.isNotEmpty()) {
                action.run {
                    val none = rows.filter { it.product.barcode.isEmpty() }.map { it.product.id }
                    if (none.isNotEmpty()) app.write { giveBarcodes(none) }
                    val wanted = rows.map { LabelCount(it.product.id, (it.count.toUIntOrNull() ?: 0u)) }.filter { it.count > 0u }
                    val used = skip.toUIntOrNull() ?: 0u
                    app.export("$title ${nowText(context)}.pdf") { labelsFile(wanted, paper, used, lang, it) }
                    open("downloads")
                }
            }
        }
    }) {
        Muted(stringResource(R.string.price_labels_long))
        rows.forEachIndexed { i, r ->
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Field(r.count, { v -> rows[i] = Wanted(r.product, v.filter(Char::isDigit).take(4)) }, r.product.name, Modifier.weight(1f), KeyboardType.Number)
                TextButton({ rows.removeAt(i) }) { Text(stringResource(R.string.remove)) }
            }
        }
        SecondButton(stringResource(R.string.add_items)) { picking = true }
        Section(stringResource(R.string.paper))
        Chips(PAPERS.map { it.first.name to stringResource(it.second) }, paper.name) { paper = LabelPaper.valueOf(it) }
        if (paper.name.startsWith("SHEET")) Field(skip, { skip = it.filter(Char::isDigit).take(2) }, stringResource(R.string.labels_used), type = KeyboardType.Number, help = stringResource(R.string.labels_used_help))
        Muted(stringResource(R.string.labels_print_help))
    }
}

@Composable
fun ScaleScreen(onBack: () -> Unit) {
    val state by rememberLoad { read { scaleSettings() } }
    val title = stringResource(R.string.scale)
    val old = (state as? Load.Ready)?.value ?: return FormScreen(title, onBack) { Loaded(state) {} }
    val app = LocalApp.current
    val action = rememberAction()
    var on by rememberSaveable { mutableStateOf(old.prefix.isNotEmpty()) }
    var prefix by rememberSaveable { mutableStateOf(old.prefix.ifEmpty { "21" }) }
    var digits by rememberSaveable { mutableStateOf(old.itemDigits.toString()) }
    var price by rememberSaveable { mutableStateOf(old.holdsPrice) }
    ClearErrorOn(action, on, prefix, digits, price)
    FormScreen(title, onBack, bottom = {
        BottomArea {
            ErrorBox(action.error)
            MainButton(stringResource(R.string.save), action) {
                action.run {
                    app.write { setScaleSettings(ScaleSettings(if (on) prefix else "", digits.toUInt(), price)) }
                    onBack()
                }
            }
        }
    }) {
        Text(stringResource(R.string.scale_long))
        SwitchRow(stringResource(R.string.use_scale), on) { on = it }
        if (on) {
            Field(prefix, { prefix = it.filter(Char::isDigit).take(2) }, stringResource(R.string.scale_prefix), type = KeyboardType.Number, help = stringResource(R.string.scale_prefix_help))
            Section(stringResource(R.string.scale_digits))
            Chips(listOf("4", "5", "6").map { it to it }, digits) { digits = it }
            Section(stringResource(R.string.scale_value))
            Chips(listOf("weight" to stringResource(R.string.scale_weight), "price" to stringResource(R.string.price)), if (price) "price" else "weight") { price = it == "price" }
            Muted(stringResource(R.string.scale_code_help))
        }
    }
}
