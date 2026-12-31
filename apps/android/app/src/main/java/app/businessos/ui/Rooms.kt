package app.businessos.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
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
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import app.businessos.R
import app.businessos.device.Scanner
import uniffi.bos_core.BatchRow
import uniffi.bos_core.Choice
import uniffi.bos_core.CountLine
import uniffi.bos_core.Product
import uniffi.bos_core.TransferLine
import uniffi.bos_core.WarehouseRow
import uniffi.bos_core.formatQuantity

@Composable
fun RoomsScreen(onBack: () -> Unit) {
    val app = LocalApp.current
    val action = rememberAction()
    val state by rememberLoad { read { warehouses() } }
    var naming by remember { mutableStateOf<WarehouseRow?>(null) }
    val new = WarehouseRow("", "", false, 0)
    FormScreen(stringResource(R.string.store_rooms), onBack) {
        Muted(stringResource(R.string.store_rooms_help))
        ErrorBox(action.error)
        Loaded(state) { rooms ->
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                for (r in rooms) Panel {
                    Column(Modifier.padding(16.dp)) {
                        AmountRow(r.name, rupees(r.stockValuePaise))
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                            if (r.current) StatusChip(stringResource(R.string.in_use), Tone.Good)
                            else TextButton({ action.run { app.write { switchWarehouse(r.id) } } }) { Text(stringResource(R.string.use_this_room)) }
                            TextButton({ naming = r }) { Text(stringResource(R.string.edit)) }
                        }
                    }
                }
            }
        }
        SecondButton(stringResource(R.string.add_room)) { naming = new }
    }
    naming?.let { r ->
        var name by rememberSaveable { mutableStateOf(r.name) }
        Ask(stringResource(R.string.store_rooms), stringResource(R.string.save), { naming = null }, name, onYes = {
            app.write { saveWarehouse(r.id.ifEmpty { newId() }, name) }
        }) { Field(name, { name = it }, stringResource(R.string.name)) }
    }
}

@Composable
fun TransfersScreen(onBack: () -> Unit, open: (String) -> Unit) {
    val app = LocalApp.current
    val action = rememberAction()
    val state by rememberLoad { read { transfers(200u) } }
    Screen(stringResource(R.string.transfers), onBack, actions = {
        IconButton({ open("newtransfer") }) { Icon(Icons.Filled.Add, stringResource(R.string.new_transfer)) }
    }) { pad ->
        LazyColumn(Modifier.padding(pad), contentPadding = PaddingValues(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            item { ErrorBox(action.error) }
            val rows = (state as? Load.Ready)?.value
            if (rows.isNullOrEmpty()) item {
                Loaded(state) { EmptyBox(R.drawable.ic_box, stringResource(R.string.nothing_here), stringResource(R.string.transfers_help), stringResource(R.string.new_transfer) to { open("newtransfer") }) }
            } else items(rows, key = { it.id }) { t ->
                Panel {
                    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        Text(t.fromName + " → " + t.toName, style = MaterialTheme.typography.titleSmall)
                        Muted(day(t.date))
                        for (i in t.items) Text(listOf(i.name, i.batchNo, formatQuantity(i.qtyE3)).filter { it.isNotEmpty() }.joinToString(" · "))
                        if (t.notes.isNotEmpty()) Muted(t.notes)
                        if (t.received) StatusChip(stringResource(R.string.arrived), Tone.Good)
                        else {
                            StatusChip(stringResource(R.string.on_the_way), Tone.Warn)
                            SecondButton(stringResource(R.string.mark_arrived), enabled = !action.busy) { action.run { app.write { receiveTransfer(t.id) } } }
                        }
                    }
                }
            }
        }
    }
}

private class MoveLine(val product: Product, val batches: List<BatchRow>, val known: List<String>, val batch: String?, val qty: String, val serials: List<String>) {
    fun with(batch: String? = this.batch, qty: String = this.qty, serials: List<String> = this.serials) = MoveLine(product, batches, known, batch, qty, serials)
}

@Composable
fun NewTransferScreen(onBack: () -> Unit) {
    val app = LocalApp.current
    val action = rememberAction()
    val state by rememberLoad { read { warehouses() } }
    val lines = remember { mutableStateListOf<MoveLine>() }
    var id by rememberSaveable { mutableStateOf("") }
    var to by rememberSaveable { mutableStateOf<String?>(null) }
    var notes by rememberSaveable { mutableStateOf("") }
    var arrived by rememberSaveable { mutableStateOf(true) }
    var picking by rememberSaveable { mutableStateOf(false) }
    if (picking) return ProductPicker(stringResource(R.string.add_items), { picking = false }) { p, _, qty ->
        val known = app.read { (if (p.hasBatches) batches(p.id, false) else listOf()) to (if (p.tracking == "serial") serials(p.id) else listOf()) }
        lines.add(MoveLine(p, known.first, known.second, null, plain(qty, 3), listOf()))
        picking = false
    }
    val rooms = (state as? Load.Ready)?.value.orEmpty()
    val here = rooms.find { it.current }
    ClearErrorOn(action, lines.toList(), to)
    FormScreen(stringResource(R.string.new_transfer), onBack, bottom = {
        BottomArea {
            ErrorBox(action.error)
            MainButton(stringResource(R.string.save), action, enabled = to != null && lines.isNotEmpty()) {
                action.run {
                    if (id.isEmpty()) id = app.read { newId() }
                    val rows = lines.map { TransferLine(it.product.id, it.batch, number(it.qty, 3, "quantity"), it.serials) }
                    app.write { transfer(id, to.orEmpty(), rows, notes, arrived) }
                    onBack()
                }
            }
        }
    }) {
        Text(stringResource(R.string.from) + ": " + here?.name.orEmpty())
        PickField(stringResource(R.string.to), rooms.filter { !it.current }.map { Choice(it.id, it.name, it.name) }, to) { to = it }
        lines.forEachIndexed { i, l ->
            Panel {
                Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Field(l.qty, { lines[i] = l.with(qty = it) }, l.product.name, type = KeyboardType.Decimal, suffix = l.product.unit)
                    if (l.batches.isNotEmpty()) BatchChips(l.batches, l.batch) { lines[i] = l.with(batch = it) }
                    if (l.product.tracking == "serial") SerialChips(l.known, l.serials) { lines[i] = l.with(qty = it.size.toString(), serials = it) }
                    TextButton({ lines.removeAt(i) }) { Text(stringResource(R.string.remove)) }
                }
            }
        }
        SecondButton(stringResource(R.string.add_items)) { picking = true }
        SwitchRow(stringResource(R.string.already_there), arrived, stringResource(R.string.already_there_help)) { arrived = it }
        Field(notes, { notes = it }, stringResource(R.string.notes), caps = KeyboardCapitalization.Sentences)
    }
}

@Composable
fun CountsScreen(onBack: () -> Unit, open: (String) -> Unit) {
    val app = LocalApp.current
    val action = rememberAction()
    val state by rememberLoad { read { counts() to today() } }
    Screen(stringResource(R.string.stock_count), onBack) { pad ->
        LazyColumn(Modifier.padding(pad)) {
            item {
                Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    Muted(stringResource(R.string.stock_count_long))
                    ErrorBox(action.error)
                    MainButton(stringResource(R.string.start_count), action) {
                        action.run {
                            val id = app.write { newId().also { startCount(it, day(today())) } }
                            open("count/$id")
                        }
                    }
                }
            }
            val rows = (state as? Load.Ready)?.value?.first.orEmpty()
            items(rows, key = { it.id }) { c ->
                ListRow(c.name, stringResource(R.string.counted_items, c.items), { open("count/${c.id}") }) {
                    if (c.finished) StatusChip(stringResource(R.string.status_done), Tone.Good) else StatusChip(stringResource(R.string.status_open), Tone.Warn)
                }
            }
        }
    }
}

/** The counting sheet. A scanned piece adds one; a typed number replaces the count. */
@Composable
fun CountScreen(id: String, onBack: () -> Unit) {
    val app = LocalApp.current
    val action = rememberAction()
    val state by rememberLoad(id) { read { countLines(id) to (counts().find { it.id == id }?.finished ?: false) } }
    var query by rememberSaveable { mutableStateOf("") }
    var scanning by remember { mutableStateOf(false) }
    var typing by remember { mutableStateOf<CountLine?>(null) }
    var finishing by remember { mutableStateOf(false) }
    val ready = (state as? Load.Ready)?.value
    val done = ready?.second == true
    Screen(stringResource(R.string.stock_count), onBack, bottom = {
        if (ready != null && !done) BottomArea { MainButton(stringResource(R.string.finish_count), action) { finishing = true } }
    }) { pad ->
        Column(Modifier.padding(pad)) {
            SearchField(query, { query = it }, Modifier.padding(horizontal = 16.dp), if (done) null else ({ scanning = true }))
            ErrorBox(action.error, Modifier.padding(16.dp))
            LazyColumn {
                val rows = ready?.first.orEmpty().filter { it.productName.contains(query.trim(), ignoreCase = true) || it.rack.contains(query.trim(), ignoreCase = true) }
                if (ready == null) item { Loaded(state) {} }
                items(rows, key = { it.productId + it.batchId }) { l ->
                    val counted = l.countedE3
                    ListRow(l.productName, listOf(l.rack, l.batchNo).filter { it.isNotEmpty() }.joinToString(" · "), { if (!done) typing = l }) {
                        Muted(stringResource(R.string.app_says, quantity(l.expectedE3, l.unit)))
                        when (counted) {
                            null -> StatusChip(stringResource(R.string.not_counted), Tone.Plain)
                            l.expectedE3 -> StatusChip(quantity(counted, l.unit), Tone.Good)
                            else -> StatusChip(quantity(counted, l.unit), Tone.Warn)
                        }
                    }
                }
            }
        }
    }
    if (scanning) Scanner({ scanning = false }) { code ->
        action.run {
            val found = app.read { scan(code) }
            if (found == null || found.product.hasBatches) query = found?.product?.name ?: code
            else app.write { countItem(id, found.product.id, "", found.qtyE3 ?: 1000, true) }
        }
    }
    typing?.let { l ->
        var qty by rememberSaveable { mutableStateOf(l.countedE3?.let { formatQuantity(it).replace(",", "") } ?: "") }
        Ask(l.productName, stringResource(R.string.save), { typing = null }, qty, qty.isNotBlank(), onYes = {
            val n = number(qty, 3, "quantity")
            app.write { countItem(id, l.productId, l.batchId, n, false) }
        }) {
            if (l.batchNo.isNotEmpty()) Muted(l.batchNo)
            Field(qty, { qty = it }, stringResource(R.string.counted), type = KeyboardType.Decimal, suffix = l.unit)
        }
    }
    if (finishing) Ask(stringResource(R.string.finish_count), stringResource(R.string.finish_count), { finishing = false }, onYes = {
        app.write { finishCount(id) }
        onBack()
    }) { Text(stringResource(R.string.finish_count_text)) }
}
