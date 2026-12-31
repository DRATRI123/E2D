package app.businessos.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import app.businessos.R
import java.time.LocalDate
import uniffi.bos_core.BatchInput
import uniffi.bos_core.BatchRow
import uniffi.bos_core.Costing
import uniffi.bos_core.Product
import uniffi.bos_core.StockChange
import uniffi.bos_core.StockReason

/** Everything about goods on the shelf, in one list. */
@Composable
fun StockScreen(onBack: () -> Unit, open: (String) -> Unit) {
    val state by rememberLoad { read { Triple(warehouses(), expiring(90), costing()) } }
    val app = LocalApp.current
    val action = rememberAction()
    Screen(stringResource(R.string.stock), onBack) { pad ->
        LazyColumn(Modifier.padding(pad)) {
            item {
                Loaded(state) { (rooms, soon, costing) ->
                    Column {
                        MenuRow(stringResource(R.string.expiring), if (soon.isEmpty()) stringResource(R.string.nothing_expires) else stringResource(R.string.batches_count, soon.size)) { open("expiring") }
                        MenuRow(stringResource(R.string.stock_count), stringResource(R.string.stock_count_help)) { open("counts") }
                        MenuRow(stringResource(R.string.store_rooms), rooms.find { it.current }?.name ?: "") { open("rooms") }
                        if (rooms.size > 1) MenuRow(stringResource(R.string.transfers), stringResource(R.string.transfers_help)) { open("transfers") }
                        MenuRow(stringResource(R.string.price_labels), stringResource(R.string.price_labels_help)) { open("labels") }
                        MenuRow(stringResource(R.string.scale), stringResource(R.string.scale_help)) { open("scale") }
                        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                            Section(stringResource(R.string.costing))
                            Chips(listOf(Costing.AVERAGE.name to stringResource(R.string.cost_average), Costing.FIFO.name to stringResource(R.string.cost_fifo)), costing.name) {
                                action.run { app.write { setCosting(Costing.valueOf(it)) } }
                            }
                            Muted(stringResource(R.string.costing_help) + " " + stringResource(R.string.ask_accountant))
                            ErrorBox(action.error)
                        }
                    }
                }
            }
        }
    }
}

@Composable
fun BatchRowItem(b: BatchRow, showProduct: Boolean, today: String, onClick: () -> Unit) = ListRow(
    if (showProduct) b.productName else b.batchNo,
    listOfNotNull(b.batchNo.takeIf { showProduct }, b.expiresOn?.let { stringResource(R.string.expires_on, day(it)) }).joinToString("\n"), onClick,
) {
    Text(quantity(b.qtyE3, b.unit))
    val end = b.expiresOn
    when {
        b.blocked -> StatusChip(stringResource(R.string.sale_stopped), Tone.Bad)
        end != null && end < today -> StatusChip(stringResource(R.string.expired_chip), Tone.Bad)
        end != null && LocalDate.parse(end) <= LocalDate.parse(today).plusDays(90) -> StatusChip(stringResource(R.string.expires_soon), Tone.Warn)
    }
}

@Composable
fun ExpiringScreen(onBack: () -> Unit) {
    var days by rememberSaveable { mutableStateOf("90") }
    val state by rememberLoad(days) { read { expiring(days.toLong()) to today() } }
    var editing by remember { mutableStateOf<BatchRow?>(null) }
    Screen(stringResource(R.string.expiring), onBack) { pad ->
        LazyColumn(Modifier.padding(pad)) {
            item {
                Column(Modifier.padding(horizontal = 16.dp)) {
                    Chips(listOf("0", "30", "90", "180").map { it to if (it == "0") stringResource(R.string.already_expired) else stringResource(R.string.in_days, it) }, days) { days = it }
                }
            }
            val rows = (state as? Load.Ready)?.value
            if (rows == null || rows.first.isEmpty()) item {
                Loaded(state) { EmptyBox(R.drawable.ic_box, stringResource(R.string.nothing_here), stringResource(R.string.nothing_expires)) }
            } else items(rows.first, key = { it.id }) { b -> BatchRowItem(b, true, rows.second) { editing = b } }
        }
    }
    editing?.let { b -> BatchDialog(b) { editing = null } }
}

@Composable
fun BatchesScreen(productId: String, onBack: () -> Unit) {
    var empty by rememberSaveable { mutableStateOf(false) }
    val state by rememberLoad(productId, empty) { read { Triple(product(productId), batches(productId, empty), today()) } }
    var editing by remember { mutableStateOf<BatchRow?>(null) }
    var giving by remember { mutableStateOf(false) }
    val ready = (state as? Load.Ready)?.value
    Screen(ready?.first?.name ?: stringResource(R.string.batches), onBack) { pad ->
        LazyColumn(Modifier.padding(pad)) {
            item {
                Loaded(state) { (p, rows, _) ->
                    Column(Modifier.padding(horizontal = 16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        AmountRow(stringResource(R.string.in_stock), quantity(p.stockE3, p.unit), strong = true)
                        val without = p.stockE3 - rows.sumOf { it.qtyE3 }
                        if (without > 0) {
                            Text(stringResource(R.string.without_batch, quantity(without, p.unit)), color = LocalWarning.current)
                            SecondButton(stringResource(R.string.give_batch)) { giving = true }
                        }
                        SwitchRow(stringResource(R.string.show_empty_batches), empty) { empty = it }
                    }
                }
            }
            if (ready != null) items(ready.second, key = { it.id }) { b -> BatchRowItem(b, false, ready.third) { editing = b } }
        }
    }
    editing?.let { b -> BatchDialog(b) { editing = null } }
    if (giving && ready != null) GiveBatch(ready.first, ready.first.stockE3 - ready.second.sumOf { it.qtyE3 }) { giving = false }
}

@Composable
private fun BatchDialog(b: BatchRow, onClose: () -> Unit) {
    val app = LocalApp.current
    var no by rememberSaveable { mutableStateOf(b.batchNo) }
    var made by rememberSaveable { mutableStateOf(b.madeOn) }
    var expires by rememberSaveable { mutableStateOf(b.expiresOn) }
    var mrp by rememberSaveable { mutableStateOf(plain(b.mrpPaise ?: 0, 2)) }
    var blocked by rememberSaveable { mutableStateOf(b.blocked) }
    Ask(b.productName, stringResource(R.string.save), onClose, no + made + expires + mrp, onYes = {
        val input = BatchInput(no, made, expires, number(mrp, 2, "mrp").takeIf { it > 0 })
        app.write { saveBatch(b.id, input, blocked) }
    }) {
        BatchFields(no, { no = it }, made, { made = it }, expires, { expires = it }, mrp) { mrp = it }
        SwitchRow(stringResource(R.string.stop_sale), blocked, stringResource(R.string.stop_sale_help)) { blocked = it }
    }
}

@Composable
private fun GiveBatch(p: Product, left: Long, onClose: () -> Unit) {
    val app = LocalApp.current
    var qty by rememberSaveable { mutableStateOf(plain(left, 3)) }
    var no by rememberSaveable { mutableStateOf("") }
    var made by rememberSaveable { mutableStateOf<String?>(null) }
    var expires by rememberSaveable { mutableStateOf<String?>(null) }
    var mrp by rememberSaveable { mutableStateOf(plain(p.mrpPaise ?: 0, 2)) }
    Ask(stringResource(R.string.give_batch), stringResource(R.string.save), onClose, no + made + expires + mrp + qty, onYes = {
        val n = number(qty, 3, "quantity")
        val batch = BatchInput(no, made, expires, number(mrp, 2, "mrp").takeIf { it > 0 })
        app.write { assignBatch(p.id, n, batch) }
    }) {
        Field(qty, { qty = it }, stringResource(R.string.quantity), type = KeyboardType.Decimal, suffix = p.unit)
        BatchFields(no, { no = it }, made, { made = it }, expires, { expires = it }, mrp) { mrp = it }
    }
}

private val REASONS = listOf(
    StockReason.CORRECTION to R.string.reason_counted, StockReason.DAMAGE to R.string.reason_damaged, StockReason.EXPIRY to R.string.reason_expired,
    StockReason.SAMPLE to R.string.reason_sample, StockReason.OWN_USE to R.string.reason_own_use, StockReason.DRYING to R.string.reason_drying,
)

/** Goods that leave or enter the shelf without a bill. The reason is always kept. */
@Composable
fun ChangeStockScreen(productId: String, onBack: () -> Unit) {
    val state by rememberLoad(productId) {
        read {
            val p = product(productId)
            Triple(p, if (p.hasBatches) batches(productId, false) else listOf(), if (p.tracking == "serial") serials(productId) else listOf())
        }
    }
    val title = stringResource(R.string.correct_stock)
    val (p, batches, known) = (state as? Load.Ready)?.value ?: return FormScreen(title, onBack) { Loaded(state) {} }
    val app = LocalApp.current
    val action = rememberAction()
    var add by rememberSaveable { mutableStateOf(false) }
    var why by rememberSaveable { mutableStateOf(StockReason.CORRECTION) }
    var qty by rememberSaveable { mutableStateOf("") }
    var reason by rememberSaveable { mutableStateOf("") }
    var batch by rememberSaveable { mutableStateOf<String?>(null) }
    var no by rememberSaveable { mutableStateOf("") }
    var made by rememberSaveable { mutableStateOf<String?>(null) }
    var expires by rememberSaveable { mutableStateOf<String?>(null) }
    var mrp by rememberSaveable { mutableStateOf(plain(p.mrpPaise ?: 0, 2)) }
    var serials by rememberSaveable { mutableStateOf(listOf<String>()) }
    var typed by rememberSaveable { mutableStateOf("") }
    ClearErrorOn(action, qty, reason, add, why, batch, no, expires, serials, typed)
    FormScreen(title, onBack, bottom = {
        BottomArea {
            ErrorBox(action.error)
            MainButton(stringResource(R.string.save), action) {
                action.run {
                    val n = number(qty, 3, "quantity")
                    val new = if (add && batch == null && p.hasBatches) BatchInput(no, made, expires, number(mrp, 2, "mrp").takeIf { it > 0 }) else BatchInput()
                    val pieces = if (add) typed.lines().map(String::trim).filter(String::isNotEmpty) else serials
                    app.write { changeStock(StockChange(p.id, if (add) n else -n, if (add) StockReason.CORRECTION else why, reason, batch, new, pieces)) }
                    onBack()
                }
            }
        }
    }) {
        Text(p.name, style = MaterialTheme.typography.titleMedium)
        Text(stringResource(R.string.now_in_stock, quantity(p.stockE3, p.unit)))
        Chips(listOf("less" to stringResource(R.string.stock_less), "add" to stringResource(R.string.stock_add)), if (add) "add" else "less") {
            add = it == "add"
            batch = null
        }
        if (!add) Chips(REASONS.map { it.first.name to stringResource(it.second) }, why.name) { why = StockReason.valueOf(it) }
        Field(qty, { qty = it }, stringResource(R.string.quantity), type = KeyboardType.Decimal, suffix = p.unit)
        if (p.hasBatches) {
            Section(stringResource(R.string.batch))
            Chips(listOf("" to stringResource(if (add) R.string.new_batch else R.string.first_expiry)) + batches.map { it.id to batchName(it) }, batch ?: "") { batch = it.ifEmpty { null } }
            if (add && batch == null) BatchFields(no, { no = it }, made, { made = it }, expires, { expires = it }, mrp) { mrp = it }
        }
        if (p.tracking == "serial") {
            if (add) SerialField(typed) {
                typed = it
                qty = it.lines().count(String::isNotBlank).toString()
            } else SerialChips(known, serials) {
                serials = it
                qty = it.size.toString()
            }
        }
        Field(reason, { reason = it }, stringResource(R.string.reason), caps = KeyboardCapitalization.Sentences, help = stringResource(R.string.reason_stock_help))
    }
}
