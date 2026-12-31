package app.businessos.device

import android.content.ClipData
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.pdf.PdfRenderer
import android.net.Uri
import android.os.Bundle
import android.os.CancellationSignal
import android.os.ParcelFileDescriptor
import android.print.PageRange
import android.print.PrintAttributes
import android.print.PrintDocumentAdapter
import android.print.PrintDocumentInfo
import android.print.PrintManager
import androidx.compose.foundation.layout.size
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.core.content.FileProvider
import app.businessos.ui.input
import app.businessos.ui.plain
import com.google.zxing.BarcodeFormat
import com.google.zxing.qrcode.QRCodeWriter
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import uniffi.bos_core.CoreException

/** Finished exports wait here, inside the app, until the owner shares or deletes them. Sample files stay apart. */
fun exportFolder(context: Context, demo: Boolean) =
    File(context.filesDir, if (demo) "exports/demo" else "exports").apply { mkdirs() }

/** Papers waiting to be shared live in the cache. Older ones are removed first. */
fun paperFile(context: Context, name: String): File {
    val dir = File(context.cacheDir, "bills").apply { mkdirs() }
    val old = System.currentTimeMillis() - 24 * 60 * 60 * 1000
    dir.listFiles()?.filter { it.lastModified() < old }?.forEach(File::delete)
    return File(dir, name.replace('/', '-'))
}

private fun mime(file: File) = when (file.extension) {
    "pdf" -> "application/pdf"
    "png" -> "image/png"
    "csv" -> "text/csv"
    "xlsx" -> "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
    else -> "application/octet-stream"
}

fun shareFile(context: Context, file: File, title: String) {
    val uri = FileProvider.getUriForFile(context, context.packageName + ".files", file)
    val send = Intent(Intent.ACTION_SEND).setType(mime(file))
        .putExtra(Intent.EXTRA_STREAM, uri)
        .putExtra(Intent.EXTRA_SUBJECT, title)
        .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    send.clipData = ClipData.newRawUri(title, uri)
    context.startActivity(Intent.createChooser(send, title))
}

fun shareText(context: Context, text: String) {
    val send = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, text)
    context.startActivity(Intent.createChooser(send, null))
}

/** Reads a file that the user picked. */
fun readPicked(context: Context, uri: Uri, limit: Int): ByteArray {
    val bytes = context.contentResolver.openInputStream(uri)?.use { input ->
        val out = java.io.ByteArrayOutputStream()
        val buffer = ByteArray(64 * 1024)
        while (out.size() <= limit) {
            val n = input.read(buffer)
            if (n < 0) break
            out.write(buffer, 0, n)
        }
        out.toByteArray()
    }
    return bytes ?: throw java.io.IOException("no data")
}

private fun <T> openPdf(file: File, block: (PdfRenderer) -> T): T =
    PdfRenderer(ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY)).use(block)

/** Pictures of the pages, for showing the bill inside the app. */
fun pdfPages(file: File, width: Int): List<ImageBitmap> = drawPages(file, width).map(Bitmap::asImageBitmap)

private fun drawPages(file: File, width: Int): List<Bitmap> = openPdf(file) { pdf ->
    (0 until minOf(pdf.pageCount, 20)).map { i ->
        pdf.openPage(i).use { page ->
            // A very long receipt is drawn smaller instead of filling the memory.
            val high = (width.toLong() * page.height / page.width).coerceAtMost(12_000).toInt()
            val bitmap = Bitmap.createBitmap(width, high, Bitmap.Config.ARGB_8888)
            bitmap.eraseColor(Color.WHITE)
            page.render(bitmap, null, null, PdfRenderer.Page.RENDER_MODE_FOR_DISPLAY)
            bitmap
        }
    }
}

/** The pages below each other as one PNG. */
fun pdfToPicture(file: File, to: File) {
    val pages = drawPages(file, 1080).take(5)
    val all = Bitmap.createBitmap(1080, pages.sumOf { it.height }, Bitmap.Config.ARGB_8888)
    val canvas = Canvas(all)
    var y = 0f
    for (p in pages) {
        canvas.drawBitmap(p, 0f, y, null)
        y += p.height
    }
    to.outputStream().use { all.compress(Bitmap.CompressFormat.PNG, 100, it) }
}

/** Hands the PDF to the printers that Android knows, for A4 and A5. */
fun printOnPaper(context: Context, file: File, title: String) {
    val adapter = object : PrintDocumentAdapter() {
        override fun onLayout(
            old: PrintAttributes?, new: PrintAttributes, cancel: CancellationSignal, done: LayoutResultCallback, extras: Bundle?,
        ) {
            if (cancel.isCanceled) return done.onLayoutCancelled()
            val pages = openPdf(file) { it.pageCount }
            val info = PrintDocumentInfo.Builder(file.name)
                .setContentType(PrintDocumentInfo.CONTENT_TYPE_DOCUMENT).setPageCount(pages).build()
            done.onLayoutFinished(info, old != new)
        }

        override fun onWrite(
            pages: Array<out PageRange>, to: ParcelFileDescriptor, cancel: CancellationSignal, done: WriteResultCallback,
        ) {
            try {
                file.inputStream().use { from -> FileOutputStream(to.fileDescriptor).use { from.copyTo(it) } }
                done.onWriteFinished(arrayOf(PageRange.ALL_PAGES))
            } catch (e: java.io.IOException) {
                done.onWriteFailed(e.message)
            }
        }
    }
    context.getSystemService(PrintManager::class.java).print(title, adapter, null)
}

fun qrPicture(text: String, size: Int): ImageBitmap {
    val code = QRCodeWriter().encode(text, BarcodeFormat.QR_CODE, size, size)
    val dots = IntArray(size * size) { if (code.get(it % size, it / size)) Color.BLACK else Color.WHITE }
    return Bitmap.createBitmap(dots, size, size, Bitmap.Config.ARGB_8888).asImageBitmap()
}

private fun shrink(b: Bitmap, side: Int): Bitmap {
    val k = side.toFloat() / maxOf(b.width, b.height)
    return if (k >= 1) b else Bitmap.createScaledBitmap(b, maxOf(1, (b.width * k).toInt()), maxOf(1, (b.height * k).toInt()), true)
}

fun smallPicture(bytes: ByteArray, side: Int): ImageBitmap? =
    BitmapFactory.decodeByteArray(bytes, 0, bytes.size)?.let { shrink(it, side).asImageBitmap() }

/** Reads a picture that the user chose, made smaller. It carries no place or camera data. */
private fun chosenPicture(context: Context, uri: Uri, side: Int): Bitmap {
    fun open() = context.contentResolver.openInputStream(uri) ?: throw java.io.IOException("no data")
    val size = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    open().use { BitmapFactory.decodeStream(it, null, size) }
    // Photos of today are too large to open whole.
    val options = BitmapFactory.Options().apply {
        inSampleSize = 1
        while (maxOf(size.outWidth, size.outHeight) / (inSampleSize * 2) >= side) inSampleSize *= 2
    }
    val picture = open().use { BitmapFactory.decodeStream(it, null, options) } ?: throw CoreException.Failed("invalid", "picture")
    return shrink(picture, side)
}

/** A logo or signature as PNG, which keeps clear parts clear. */
fun smallPicture(context: Context, uri: Uri, side: Int): ByteArray =
    java.io.ByteArrayOutputStream().also { chosenPicture(context, uri, side).compress(Bitmap.CompressFormat.PNG, 100, it) }.toByteArray()

/** A photo of a paper as JPEG: large enough to read, small enough to keep many. */
fun photo(context: Context, uri: Uri): ByteArray {
    val picture = chosenPicture(context, uri, 1600)
    // The core takes up to 400 KB. A photo with much detail gets a little coarser instead of being refused.
    val tries = listOf(80, 60, 40, 20).asSequence().map { quality ->
        java.io.ByteArrayOutputStream().also { picture.compress(Bitmap.CompressFormat.JPEG, quality, it) }.toByteArray()
    }
    return tries.firstOrNull { it.size < 400_000 } ?: throw CoreException.Failed("picture_too_large", "")
}
