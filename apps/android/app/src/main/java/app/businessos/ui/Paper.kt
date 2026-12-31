package app.businessos.ui

import android.content.Context
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import app.businessos.AppState
import app.businessos.R
import app.businessos.device.DOTS_58
import app.businessos.device.DOTS_80
import app.businessos.device.paperFile
import app.businessos.device.pdfPages
import app.businessos.device.pdfToPicture
import app.businessos.device.printOnPaper
import app.businessos.device.printReceipt
import app.businessos.device.qrPicture
import app.businessos.device.shareFile
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.bos_core.Paper

val Paper.isReceipt get() = this == Paper.MM80 || this == Paper.MM58

/** Makes the PDF in the language chosen in the settings. [paper] null uses the usual paper. */
suspend fun AppState.billFile(context: Context, id: String, paper: Paper? = null, copies: Int = 1): File {
    val number = read { bill(id, false) }.row.number
    val pdf = read {
        val look = docSettings().print
        billPdf(id, setting("bill_language") ?: "en", look.copy(paper = paper ?: look.paper), copies.toUByte())
    }
    return withContext(Dispatchers.IO) { paperFile(context, "$number.pdf").apply { writeBytes(pdf) } }
}

suspend fun AppState.receiptFile(context: Context, payment: String, paper: Paper = Paper.MM80): File {
    val number = read { payment(payment) }.number.ifEmpty { "receipt" }
    val pdf = read { receiptPdf(payment, setting("bill_language") ?: "en", paper) }
    return withContext(Dispatchers.IO) { paperFile(context, "$number.pdf").apply { writeBytes(pdf) } }
}

suspend fun AppState.printerPaper(): Paper = if (read { setting("printer_paper") } == "58") Paper.MM58 else Paper.MM80

/** Sends a receipt to the chosen Bluetooth printer. */
suspend fun AppState.sendToPrinter(context: Context, address: String, make: suspend (Paper) -> File) {
    val paper = printerPaper()
    val file = make(paper)
    withContext(Dispatchers.IO) { printReceipt(context, address, file, if (paper == Paper.MM58) DOTS_58 else DOTS_80) }
}

@Composable
fun ShareDialog(id: String, number: String, onClose: () -> Unit, onText: () -> Unit) {
    val app = LocalApp.current
    val context = LocalContext.current
    val action = rememberAction()
    AlertDialog(
        onDismissRequest = onClose,
        title = { Text(stringResource(R.string.share)) },
        text = {
            androidx.compose.foundation.layout.Column {
                MenuRow(stringResource(R.string.share_pdf)) {
                    action.run {
                        shareFile(context, app.billFile(context, id), number)
                        onClose()
                    }
                }
                MenuRow(stringResource(R.string.share_picture)) {
                    action.run {
                        val pdf = app.billFile(context, id)
                        val picture = paperFile(context, "$number.png")
                        withContext(Dispatchers.IO) { pdfToPicture(pdf, picture) }
                        shareFile(context, picture, number)
                        onClose()
                    }
                }
                MenuRow(stringResource(R.string.share_text)) {
                    onText()
                    onClose()
                }
                if (action.busy) Waiting()
                ErrorBox(action.error)
            }
        },
        confirmButton = { TextButton(onClose) { Text(stringResource(R.string.close)) } },
    )
}

@Composable
fun PrintDialog(id: String, number: String, onClose: () -> Unit, open: (String) -> Unit) {
    val app = LocalApp.current
    val context = LocalContext.current
    val action = rememberAction()
    val state by rememberLoad { read { Triple(setting("printer").orEmpty(), setting("printer_name").orEmpty(), docSettings().print.paper) } }
    var copies by remember { mutableStateOf("1") }
    AlertDialog(
        onDismissRequest = onClose,
        title = { Text(stringResource(R.string.print)) },
        text = {
            androidx.compose.foundation.layout.Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Loaded(state) { (printer, name, usual) ->
                    androidx.compose.foundation.layout.Column {
                        MenuRow(stringResource(R.string.receipt_printer), name.ifEmpty { stringResource(R.string.choose_printer) }) {
                            if (printer.isEmpty()) {
                                onClose()
                                open("printer")
                            } else action.run {
                                app.sendToPrinter(context, printer) { app.billFile(context, id, it) }
                                onClose()
                            }
                        }
                        MenuRow(stringResource(R.string.page_printer), stringResource(R.string.page_printer_help)) {
                            action.run {
                                val paper = if (usual.isReceipt) Paper.A4 else usual
                                printOnPaper(context, app.billFile(context, id, paper, copies.toInt()), number)
                                onClose()
                            }
                        }
                        Muted(stringResource(R.string.copies))
                        Chips(listOf("1", "2", "3").map { it to it }, copies) { copies = it }
                        Muted(stringResource(R.string.copies_help))
                    }
                }
                if (action.busy) Waiting()
                ErrorBox(action.error)
            }
        },
        confirmButton = { TextButton(onClose) { Text(stringResource(R.string.close)) } },
    )
}

/** The code holds the exact amount. The money counts only when the shop sees it and writes it down. */
@Composable
fun UpiQr(link: String, amount: Long, onClose: () -> Unit) {
    val picture = remember(link) { qrPicture(link, 640).asImageBitmap() }
    AlertDialog(
        onDismissRequest = onClose,
        title = { Text(stringResource(R.string.pay_by_upi, rupees(amount))) },
        text = {
            androidx.compose.foundation.layout.Column(
                Modifier.fillMaxWidth(), Arrangement.spacedBy(12.dp), Alignment.CenterHorizontally,
            ) {
                Image(picture, stringResource(R.string.show_upi_qr), Modifier.size(240.dp))
                Text(stringResource(R.string.qr_no_proof))
            }
        },
        confirmButton = { TextButton(onClose) { Text(stringResource(R.string.close)) } },
    )
}

/** Shows the PDF itself, so what the owner sees is what the customer gets. */
@Composable
fun PdfScreen(title: String, onBack: () -> Unit, key: Any?, make: suspend AppState.(Context) -> File) {
    val context = LocalContext.current
    val width = LocalResources.current.displayMetrics.widthPixels.coerceIn(720, 1440)
    val state by rememberLoad(key) {
        val file = make(context)
        file to withContext(Dispatchers.IO) { pdfPages(file, width) }
    }
    val ready = (state as? Load.Ready)?.value
    Screen(title, onBack, actions = {
        if (ready != null) TextButton({ shareFile(context, ready.first, ready.first.nameWithoutExtension) }) { Text(stringResource(R.string.share)) }
    }) { pad ->
        LazyColumn(Modifier.padding(pad), contentPadding = PaddingValues(12.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            if (ready == null) item { Loaded(state) {} }
            else itemsIndexed(ready.second) { i, page ->
                Image(
                    page.asImageBitmap(), stringResource(R.string.page_of, i + 1, ready.second.size),
                    Modifier.fillMaxWidth(), contentScale = ContentScale.FillWidth,
                )
            }
        }
    }
}
