package app.businessos.device

import android.content.ClipData
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Color
import android.graphics.pdf.PdfRenderer
import android.os.ParcelFileDescriptor
import androidx.core.content.FileProvider
import java.io.File

/** Bills waiting to be shared live in the cache. Older ones are removed first. */
fun writeBillFile(context: Context, number: String, pdf: ByteArray): File {
    val dir = File(context.cacheDir, "bills").apply { mkdirs() }
    val old = System.currentTimeMillis() - 24 * 60 * 60 * 1000
    dir.listFiles()?.filter { it.lastModified() < old }?.forEach(File::delete)
    return File(dir, number.replace('/', '-') + ".pdf").apply { writeBytes(pdf) }
}

fun shareBill(context: Context, file: File, title: String) {
    val uri = FileProvider.getUriForFile(context, context.packageName + ".files", file)
    val send = Intent(Intent.ACTION_SEND).setType("application/pdf")
        .putExtra(Intent.EXTRA_STREAM, uri)
        .putExtra(Intent.EXTRA_SUBJECT, title)
        .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    send.clipData = ClipData.newRawUri(title, uri)
    context.startActivity(Intent.createChooser(send, title))
}

/** Pictures of the pages, for showing the bill inside the app. */
fun pdfPages(file: File, width: Int): List<Bitmap> =
    PdfRenderer(ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY)).use { pdf ->
        (0 until minOf(pdf.pageCount, 20)).map { i ->
            pdf.openPage(i).use { page ->
                val bitmap = Bitmap.createBitmap(width, width * page.height / page.width, Bitmap.Config.ARGB_8888)
                bitmap.eraseColor(Color.WHITE)
                page.render(bitmap, null, null, PdfRenderer.Page.RENDER_MODE_FOR_DISPLAY)
                bitmap
            }
        }
    }
