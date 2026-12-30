package app.businessos.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import app.businessos.R
import uniffi.bos_core.DaySales
import uniffi.bos_core.Home

@Composable
fun HomeScreen(open: (String) -> Unit, tab: (String) -> Unit) {
    val state by rememberLoad { read { business() to home() } }
    val name = (state as? Load.Ready)?.value?.first?.name.orEmpty()
    Screen(name, onBack = null) { pad ->
        Column(
            Modifier.padding(pad).fillMaxSize().verticalScroll(rememberScrollState()).padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Loaded(state) { (_, h) -> HomeContent(h, open, tab) }
            Spacer(Modifier.height(72.dp)) // room for the New bill button
        }
    }
}

@Composable
private fun HomeContent(h: Home, open: (String) -> Unit, tab: (String) -> Unit) {
    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
        if (h.products == 0L) Panel {
            EmptyBox(
                R.drawable.ic_box, stringResource(R.string.start_title), stringResource(R.string.start_text),
                stringResource(R.string.add_product) to { open("product/new") },
            )
        }
        Metric(
            stringResource(R.string.sales_today), h.salesToday,
            pluralStringResource(R.plurals.bills, h.billsToday.toInt(), h.billsToday.toInt()),
        ) { tab("bills") }
        Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            Metric(stringResource(R.string.received_today), h.receivedToday, null, Modifier.weight(1f)) { tab("bills") }
            Metric(stringResource(R.string.to_receive), h.receivable, null, Modifier.weight(1f)) { tab("parties") }
        }
        if (h.week.any { it.amount > 0 }) WeekChart(h.week)
        if (h.products > 0L) {
            if (h.lowStock > 0) Panel(onClick = { tab("products") }) {
                Row(Modifier.padding(16.dp), Arrangement.spacedBy(12.dp)) {
                    StatusChip(stringResource(R.string.low_stock), Tone.Warn)
                    Text(pluralStringResource(R.plurals.low_stock_items, h.lowStock.toInt(), h.lowStock.toInt()))
                }
            }
            Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                SecondButton(stringResource(R.string.add_product), Modifier.weight(1f)) { open("product/new") }
                SecondButton(stringResource(R.string.add_customer), Modifier.weight(1f)) { open("partyform/new") }
            }
        }
    }
}

@Composable
private fun Metric(label: String, paise: Long, note: String?, modifier: Modifier = Modifier, onClick: () -> Unit) {
    Panel(modifier, onClick) {
        Column(Modifier.padding(16.dp)) {
            Muted(label)
            Text(rupees(paise), style = MaterialTheme.typography.titleLarge)
            if (note != null) Muted(note)
        }
    }
}

@Composable
private fun WeekChart(week: List<DaySales>) {
    val bar = MaterialTheme.colorScheme.primary
    val rest = MaterialTheme.colorScheme.outlineVariant
    val top = week.maxOf { it.amount }.coerceAtLeast(1)
    val spoken = week.map { "${it.date}: ${rupees(it.amount)}" }.joinToString()
    val title = stringResource(R.string.last_7_days)
    Panel(Modifier.clearAndSetSemantics { contentDescription = "$title. $spoken" }) {
        Column(Modifier.padding(16.dp)) {
            Row(Modifier.fillMaxWidth(), Arrangement.SpaceBetween) {
                Muted(title)
                Muted(stringResource(R.string.highest, rupees(top)))
            }
            Canvas(Modifier.fillMaxWidth().height(96.dp).padding(top = 12.dp)) {
                val slot = size.width / week.size
                val wide = slot * 0.55f
                week.forEachIndexed { i, d ->
                    // Whole-number share of the height; a day without sales is a thin line.
                    val h = (size.height * (d.amount * 1000 / top) / 1000).coerceAtLeast(2.dp.toPx())
                    drawRoundRect(
                        if (d.amount > 0) bar else rest,
                        Offset(slot * i + (slot - wide) / 2, size.height - h), Size(wide, h), CornerRadius(4.dp.toPx()),
                    )
                }
            }
            Row(Modifier.fillMaxWidth().padding(top = 4.dp)) {
                for (d in week) Text(
                    d.date.take(2), Modifier.weight(1f), MaterialTheme.colorScheme.onSurfaceVariant,
                    textAlign = TextAlign.Center, style = MaterialTheme.typography.labelMedium,
                )
            }
        }
    }
}
