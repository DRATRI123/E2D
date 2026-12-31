package app.businessos.ui

import androidx.annotation.DrawableRes
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.ArrowDropDown
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.Clear
import androidx.compose.material.icons.filled.DateRange
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.filled.Warning
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DatePicker
import androidx.compose.material3.DatePickerDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.rememberDatePickerState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.businessos.R
import app.businessos.device.CAN_SCAN
import app.businessos.device.device
import app.businessos.device.language
import java.time.LocalDate
import uniffi.bos_core.label
import uniffi.bos_core.Choice
import uniffi.bos_core.CoreException
import uniffi.bos_core.DocType
import uniffi.bos_core.formatMoney
import uniffi.bos_core.formatQuantity

fun rupees(paise: Long): String = "₹\u00A0" + formatMoney(paise)

fun quantity(e3: Long, unit: String): String = formatQuantity(e3) + "\u00A0" + unit

@Composable
fun Choice.label(): String = if (language() == "hi") nameHi else nameEn

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun Screen(
    title: String,
    onBack: (() -> Unit)?,
    actions: @Composable RowScope.() -> Unit = {},
    bottom: @Composable () -> Unit = {},
    content: @Composable (PaddingValues) -> Unit,
) {
    Scaffold(
        topBar = {
            TopAppBar(
                title = {
                    Text(title, Modifier.semantics { heading() }, maxLines = 1, overflow = TextOverflow.Ellipsis)
                },
                navigationIcon = {
                    if (onBack != null) IconButton(onBack) {
                        Icon(Icons.AutoMirrored.Filled.ArrowBack, stringResource(R.string.back))
                    }
                },
                actions = actions,
            )
        },
        bottomBar = bottom,
        content = content,
    )
}

/** A scrolling form. The keyboard pushes it up, so the active field stays visible. */
@Composable
fun FormScreen(
    title: String,
    onBack: (() -> Unit)?,
    actions: @Composable RowScope.() -> Unit = {},
    bottom: @Composable () -> Unit = {},
    content: @Composable ColumnScope.() -> Unit,
) = Screen(title, onBack, actions, bottom) { pad ->
    Column(
        Modifier.padding(pad).consumeWindowInsets(pad).imePadding().verticalScroll(rememberScrollState())
            .fillMaxSize().padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
        content = content,
    )
}

@Composable
fun MainButton(text: String, action: Action, modifier: Modifier = Modifier, enabled: Boolean = true, onClick: () -> Unit) {
    Button(onClick, modifier.fillMaxWidth().heightIn(min = 52.dp), enabled = enabled && !action.busy) {
        if (action.busy) CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp) else Text(text)
    }
}

@Composable
fun SecondButton(text: String, modifier: Modifier = Modifier, enabled: Boolean = true, onClick: () -> Unit) {
    val colors = ButtonDefaults.outlinedButtonColors(contentColor = MaterialTheme.colorScheme.primary)
    OutlinedButton(onClick, modifier.heightIn(min = 48.dp), enabled = enabled, colors = colors) { Text(text, textAlign = TextAlign.Center) }
}

@Composable
fun Field(
    value: String,
    onChange: (String) -> Unit,
    label: String,
    modifier: Modifier = Modifier,
    type: KeyboardType = KeyboardType.Text,
    caps: KeyboardCapitalization = KeyboardCapitalization.Words,
    help: String? = null,
    prefix: String? = null,
    suffix: String? = null,
    lines: Int = 1,
    limit: Int = if (lines > 1) 500 else 200,
    trailing: (@Composable () -> Unit)? = null,
) {
    OutlinedTextField(
        value = value,
        onValueChange = { onChange(it.take(limit)) },
        label = { Text(label) },
        modifier = modifier.fillMaxWidth(),
        keyboardOptions = KeyboardOptions(capitalization = caps, keyboardType = type),
        supportingText = help?.let { { Text(it) } },
        prefix = prefix?.let { { Text("$it ") } },
        suffix = suffix?.let { { Text(it) } },
        singleLine = lines == 1,
        maxLines = lines,
        trailingIcon = trailing,
    )
}

@Composable
fun MoneyField(value: String, onChange: (String) -> Unit, label: String, modifier: Modifier = Modifier, help: String? = null) =
    Field(value, onChange, label, modifier, KeyboardType.Decimal, help = help, prefix = "₹", trailing = {
        if (value.isNotEmpty()) IconButton({ onChange("") }) {
            Icon(Icons.Filled.Clear, stringResource(R.string.clear))
        }
    })

@Composable
fun SwitchRow(text: String, on: Boolean, help: String? = null, onChange: (Boolean) -> Unit) {
    Row(
        Modifier.fillMaxWidth().toggleable(on, role = Role.Switch, onValueChange = onChange).heightIn(min = 48.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f).padding(end = 12.dp)) {
            Text(text, style = MaterialTheme.typography.bodyLarge)
            if (help != null) Muted(help)
        }
        Switch(on, onCheckedChange = null)
    }
}

/** A field that opens a list. Long lists can be searched. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun PickField(label: String, options: List<Choice>, selected: String?, help: String? = null, onPick: (String) -> Unit) {
    var open by remember { mutableStateOf(false) }
    val current = options.find { it.code == selected }?.label() ?: ""
    Box {
        OutlinedTextField(
            value = current,
            onValueChange = {},
            readOnly = true,
            label = { Text(label) },
            trailingIcon = { Icon(Icons.Filled.ArrowDropDown, null) },
            supportingText = help?.let { { Text(it) } },
            modifier = Modifier.fillMaxWidth().focusProperties { canFocus = false },
        )
        // This layer takes the tap, so it must also carry the name and value for screen readers.
        Box(
            Modifier.matchParentSize().clickable(role = Role.DropdownList) { open = true }
                .semantics { contentDescription = "$label: $current" },
        )
    }
    if (!open) return
    var query by remember { mutableStateOf("") }
    ModalBottomSheet({ open = false }) {
        Text(label, Modifier.padding(horizontal = 24.dp).semantics { heading() }, style = MaterialTheme.typography.titleLarge)
        if (options.size > 12) SearchField(query, { query = it }, Modifier.padding(horizontal = 16.dp))
        val shown = options.filter { query in it.nameHi || it.nameEn.contains(query.trim(), ignoreCase = true) }
        // A long list keeps its height while a search makes it shorter.
        LazyColumn(Modifier.imePadding().heightIn(min = if (options.size > 12) 480.dp else 0.dp)) {
            items(shown, key = { it.code }) { o ->
                Row(
                    Modifier.fillMaxWidth().selectable(o.code == selected, role = Role.RadioButton) {
                        onPick(o.code)
                        open = false
                    }.heightIn(min = 52.dp).padding(horizontal = 24.dp, vertical = 8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(o.label(), Modifier.weight(1f), style = MaterialTheme.typography.bodyLarge)
                    if (o.code == selected) Icon(Icons.Filled.Check, null, tint = MaterialTheme.colorScheme.primary)
                }
            }
        }
    }
}

@Composable
fun SearchField(query: String, onChange: (String) -> Unit, modifier: Modifier = Modifier, onScan: (() -> Unit)? = null) {
    OutlinedTextField(
        value = query,
        onValueChange = onChange,
        placeholder = { Text(stringResource(R.string.search)) },
        leadingIcon = { Icon(Icons.Filled.Search, null) },
        trailingIcon = {
            when {
                query.isNotEmpty() -> IconButton({ onChange("") }) {
                    Icon(Icons.Filled.Clear, stringResource(R.string.clear))
                }
                onScan != null -> ScanButton(onScan)
            }
        },
        singleLine = true,
        modifier = modifier.fillMaxWidth(),
    )
}

/** Without a camera there is no button. A scanner on a cable types into the field by itself. */
@Composable
fun ScanButton(onScan: () -> Unit) {
    if (CAN_SCAN) IconButton(onScan) { Icon(painterResource(R.drawable.ic_scan), stringResource(R.string.scan_barcode)) }
}

@Composable
fun Muted(text: String, modifier: Modifier = Modifier) =
    Text(text, modifier, MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium)

@Composable
fun Section(text: String) = Text(
    text, Modifier.padding(top = 8.dp).semantics { heading() }, MaterialTheme.colorScheme.primary,
    style = MaterialTheme.typography.titleSmall,
)

@Composable
fun Panel(modifier: Modifier = Modifier, onClick: (() -> Unit)? = null, content: @Composable ColumnScope.() -> Unit) {
    val colors = CardDefaults.cardColors(MaterialTheme.colorScheme.surfaceContainer)
    if (onClick == null) Card(modifier.fillMaxWidth(), colors = colors, content = content)
    else Card(onClick, modifier.fillMaxWidth(), colors = colors, content = content)
}

/** A label on the left and an amount on the right. Read together by a screen reader. */
@Composable
fun AmountRow(label: String, value: String, strong: Boolean = false, color: Color = Color.Unspecified) {
    val style = if (strong) MaterialTheme.typography.titleLarge else MaterialTheme.typography.bodyLarge
    Row(
        Modifier.fillMaxWidth().semantics(mergeDescendants = true) {},
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(label, Modifier.weight(1f, fill = false).padding(end = 12.dp), color, style = style)
        Text(value, color = color, style = style, textAlign = TextAlign.End)
    }
}

enum class Tone { Good, Warn, Bad, Plain }

/** State is always written in words; colour only supports it. */
@Composable
fun StatusChip(text: String, tone: Tone) {
    val c = MaterialTheme.colorScheme
    val (back, front) = when (tone) {
        Tone.Good -> c.primaryContainer to c.onPrimaryContainer
        Tone.Warn -> c.surfaceVariant to LocalWarning.current
        Tone.Bad -> c.errorContainer to c.onErrorContainer
        Tone.Plain -> c.surfaceVariant to c.onSurface
    }
    Surface(color = back, contentColor = front, shape = MaterialTheme.shapes.small) {
        Text(text, Modifier.padding(horizontal = 8.dp, vertical = 2.dp), style = MaterialTheme.typography.labelMedium)
    }
}

@Composable
fun ErrorBox(error: Throwable?, modifier: Modifier = Modifier) {
    if (error == null) return
    val text = errorText(device(), error)
    Surface(
        modifier.fillMaxWidth().testTag("error").semantics { liveRegion = LiveRegionMode.Assertive },
        color = MaterialTheme.colorScheme.errorContainer,
        contentColor = MaterialTheme.colorScheme.onErrorContainer,
        shape = MaterialTheme.shapes.medium,
    ) {
        Column {
            Row(Modifier.padding(12.dp), verticalAlignment = Alignment.CenterVertically) {
                Icon(Icons.Filled.Warning, null)
                Spacer(Modifier.width(12.dp))
                Text(text)
            }
            if (error is CoreException.NotAllowed) AskApproval(error)
        }
    }
}

@Composable
fun Waiting() = Box(Modifier.testTag("waiting").fillMaxWidth().padding(48.dp), Alignment.Center) { CircularProgressIndicator() }

@Composable
fun EmptyBox(@DrawableRes icon: Int, title: String, text: String, action: Pair<String, () -> Unit>? = null) {
    Column(
        Modifier.fillMaxWidth().padding(32.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Icon(painterResource(icon), null, Modifier.size(48.dp), MaterialTheme.colorScheme.primary)
        Text(title, style = MaterialTheme.typography.titleLarge, textAlign = TextAlign.Center)
        Text(text, color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center)
        if (action != null) Button(action.second, Modifier.heightIn(min = 48.dp)) { Text(action.first) }
    }
}

/** A question or a short form. It closes when [onYes] has worked, and shows the problem when not. */
@Composable
fun Ask(
    title: String,
    yes: String,
    onClose: () -> Unit,
    typed: Any? = null,
    enabled: Boolean = true,
    no: String = stringResource(R.string.close),
    onYes: suspend () -> Unit,
    content: @Composable ColumnScope.() -> Unit,
) {
    val action = rememberAction()
    ClearErrorOn(action, typed)
    AlertDialog(
        onDismissRequest = onClose,
        title = { Text(title) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), Arrangement.spacedBy(8.dp)) {
                content()
                ErrorBox(action.error)
            }
        },
        confirmButton = {
            TextButton({
                action.run {
                    onYes()
                    onClose()
                }
            }, enabled = enabled && !action.busy) { Text(yes) }
        },
        dismissButton = { TextButton(onClose) { Text(no) } },
    )
}

/** Asks for the reason that is kept with a cancelled record. */
@Composable
fun AskReason(title: String, text: String, onClose: () -> Unit, onYes: suspend (String) -> Unit) {
    var reason by rememberSaveable { mutableStateOf("") }
    Ask(title, title, onClose, reason, reason.isNotBlank(), stringResource(R.string.keep), { onYes(reason) }) {
        Text(text)
        Field(reason, { reason = it }, stringResource(R.string.reason), caps = KeyboardCapitalization.Sentences)
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun Chips(options: List<Pair<String, String>>, selected: String?, onPick: (String) -> Unit) {
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        for ((code, label) in options) FilterChip(selected == code, { onPick(code) }, { Text(label) })
    }
}

/** 2026-12-31 as people write it: 31-12-2026. */
fun day(iso: String): String = iso.split("-").reversed().joinToString("-")

/** A word of the core in the app language, for example a document type. */
@Composable
fun word(key: String): String = label(key, language())

@Composable
fun DocType.label(): String = word(name.lowercase().replace('_', '-'))

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun DateField(label: String, value: String?, help: String? = null, canClear: Boolean = false, onPick: (String?) -> Unit) {
    var open by remember { mutableStateOf(false) }
    Box {
        OutlinedTextField(
            value = value?.let(::day).orEmpty(),
            onValueChange = {},
            readOnly = true,
            label = { Text(label) },
            trailingIcon = { Icon(Icons.Filled.DateRange, null) },
            supportingText = help?.let { { Text(it) } },
            modifier = Modifier.fillMaxWidth().focusProperties { canFocus = false },
        )
        Box(
            Modifier.matchParentSize().clickable(role = Role.Button) { open = true }
                .semantics { contentDescription = "$label: ${value?.let(::day).orEmpty()}" },
        )
    }
    if (!open) return
    val millis = value?.let { LocalDate.parse(it).toEpochDay() * DAY }
    val picker = rememberDatePickerState(initialSelectedDateMillis = millis)
    DatePickerDialog({ open = false }, confirmButton = {
        TextButton({
            open = false
            picker.selectedDateMillis?.let { onPick(LocalDate.ofEpochDay(it / DAY).toString()) }
        }) { Text(stringResource(R.string.done)) }
    }, dismissButton = {
        TextButton({
            open = false
            if (canClear) onPick(null)
        }) { Text(stringResource(if (canClear) R.string.no_date else R.string.close)) }
    }) { DatePicker(picker) }
}

private const val DAY = 24 * 60 * 60 * 1000L

/** An old error goes away as soon as the user corrects something. */
@Composable
fun ClearErrorOn(action: Action, vararg typed: Any?) = LaunchedEffect(*typed) { action.error = null }

/** Shows waiting, error or the loaded value. */
@Composable
fun <T> Loaded(state: Load<T>, content: @Composable (T) -> Unit) = when (state) {
    is Load.Waiting -> Waiting()
    is Load.Failed -> ErrorBox(state.error, Modifier.padding(16.dp))
    is Load.Ready -> content(state.value)
}

/** The rows of a paged list, with its waiting, error and empty states. */
fun <T> LazyListScope.pagedRows(
    paged: Paged<T>,
    empty: @Composable () -> Unit,
    row: @Composable (T) -> Unit,
) {
    // Without keys the list stays at its top when a newer record is added above.
    itemsIndexed(paged.items) { i, it ->
        if (i >= paged.items.size - 15) LaunchedEffect(paged, paged.items.size) { paged.next() }
        row(it)
        HorizontalDivider(Modifier.padding(horizontal = 16.dp), color = MaterialTheme.colorScheme.outlineVariant)
    }
    item {
        val error = paged.error
        when {
            error != null -> ErrorBox(error, Modifier.padding(16.dp))
            !paged.ready -> Waiting()
            paged.items.isEmpty() -> empty()
        }
    }
}

@Composable
fun ListRow(title: String, subtitle: String, onClick: () -> Unit, trailing: @Composable ColumnScope.() -> Unit) {
    Row(
        Modifier.fillMaxWidth().clickable(onClick = onClick).heightIn(min = 64.dp).padding(horizontal = 16.dp, vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f).padding(end = 12.dp)) {
            Text(title, style = MaterialTheme.typography.bodyLarge, maxLines = 2, overflow = TextOverflow.Ellipsis)
            if (subtitle.isNotEmpty()) Muted(subtitle)
        }
        Column(horizontalAlignment = Alignment.End, verticalArrangement = Arrangement.spacedBy(2.dp), content = trailing)
    }
}

@Composable
fun MenuRow(title: String, subtitle: String? = null, icon: ImageVector? = null, onClick: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().clickable(onClick = onClick, role = Role.Button).heightIn(min = 56.dp)
            .padding(horizontal = 16.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (icon != null) Icon(icon, null, Modifier.padding(end = 16.dp), MaterialTheme.colorScheme.primary)
        Column(Modifier.weight(1f)) {
            Text(title, style = MaterialTheme.typography.bodyLarge)
            if (subtitle != null) Muted(subtitle)
        }
    }
}
