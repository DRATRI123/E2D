package app.businessos.device

import android.annotation.SuppressLint
import android.bluetooth.BluetoothDevice
import android.bluetooth.BluetoothManager
import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.pdf.PdfRenderer
import android.os.ParcelFileDescriptor
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.IOException
import java.io.OutputStream
import java.util.UUID

/** Serial port profile: how 58 mm and 80 mm Bluetooth receipt printers talk. */
private val SERIAL = UUID.fromString("00001101-0000-1000-8000-00805F9B34FB")

/** Paired devices, or null when Bluetooth is missing or switched off. */
@SuppressLint("MissingPermission") // The screen asks for the permission first.
fun pairedDevices(context: Context): List<BluetoothDevice>? {
    val adapter = context.getSystemService(BluetoothManager::class.java)?.adapter ?: return null
    return if (adapter.isEnabled) adapter.bondedDevices.sortedBy { it.name.orEmpty() } else null
}

/** Dots across the paper: 80 mm and 58 mm printers. */
const val DOTS_80 = 576
const val DOTS_58 = 384

private const val STRIP = 128

@SuppressLint("MissingPermission")
private fun send(context: Context, address: String, write: (OutputStream) -> Unit) {
    val adapter = context.getSystemService(BluetoothManager::class.java)?.adapter ?: throw IOException("Bluetooth")
    adapter.getRemoteDevice(address).createRfcommSocketToServiceRecord(SERIAL).use { socket ->
        socket.connect()
        val out = socket.outputStream
        write(out)
        out.flush()
        // Closing at once cuts off slow printers.
        Thread.sleep(1500)
    }
}

/** Prints a receipt PDF as a picture, because most printers have no Hindi letters. */
fun printReceipt(context: Context, address: String, pdf: File, dots: Int) =
    send(context, address) { receipt(pdf, dots, it) }

/** Writes the picture in low strips: small printers cannot hold a whole bill in memory. */
fun receipt(pdf: File, dots: Int, out: OutputStream) {
    out.write(byteArrayOf(0x1B, 0x40)) // reset
    PdfRenderer(ParcelFileDescriptor.open(pdf, ParcelFileDescriptor.MODE_READ_ONLY)).use { r ->
        val strip = Bitmap.createBitmap(dots, STRIP, Bitmap.Config.ARGB_8888)
        for (i in 0 until r.pageCount) r.openPage(i).use { page ->
            val scale = dots.toFloat() / page.width
            val height = (page.height * scale).toInt()
            for (top in 0 until height step STRIP) {
                strip.eraseColor(Color.WHITE)
                val move = Matrix().apply {
                    setScale(scale, scale)
                    postTranslate(0f, -top.toFloat())
                }
                page.render(strip, null, move, PdfRenderer.Page.RENDER_MODE_FOR_PRINT)
                out.write(picture(strip, minOf(STRIP, height - top)))
            }
        }
    }
    out.write("\n\n\n".toByteArray(Charsets.US_ASCII))
    out.write(byteArrayOf(0x1D, 0x56, 66, 0)) // cut, where the printer has a knife
}

/** Opens a cash drawer that hangs on the receipt printer. */
fun openDrawer(context: Context, address: String) = send(context, address) { it.write(byteArrayOf(0x1B, 0x70, 0, 25, 120)) }

/** Prints plain English as text and [hindi] as a picture. */
fun printTest(context: Context, address: String, english: String, hindi: String) = send(context, address) {
    it.write(testReceipt(english, hindi))
}

fun testReceipt(english: String, hindi: String): ByteArray = ByteArrayOutputStream().apply {
    write(byteArrayOf(0x1B, 0x40)) // reset
    write(byteArrayOf(0x1B, 0x61, 1)) // centre
    write("$english\n".toByteArray(Charsets.US_ASCII))
    write(picture(textBitmap(hindi, DOTS_58)))
    write("12,34,567.89\n\n\n\n".toByteArray(Charsets.US_ASCII))
}.toByteArray()

private fun textBitmap(text: String, width: Int): Bitmap {
    val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        textSize = 36f
        textAlign = Paint.Align.CENTER
        color = Color.BLACK
    }
    return Bitmap.createBitmap(width, 60, Bitmap.Config.ARGB_8888).apply {
        eraseColor(Color.WHITE)
        Canvas(this).drawText(text, width / 2f, 42f, paint)
    }
}

/** ESC/POS raster picture of the first rows: one bit per dot, dark dots are 1. */
private fun picture(b: Bitmap, rows: Int = b.height): ByteArray {
    val rowBytes = b.width / 8
    val pixels = IntArray(b.width * rows)
    b.getPixels(pixels, 0, b.width, 0, 0, b.width, rows)
    val out = ByteArray(8 + rowBytes * rows)
    byteArrayOf(
        0x1D, 0x76, 0x30, 0, rowBytes.toByte(), (rowBytes shr 8).toByte(), rows.toByte(), (rows shr 8).toByte(),
    ).copyInto(out)
    for (y in 0 until rows) for (x in 0 until rowBytes * 8) {
        val p = pixels[y * b.width + x]
        // Brightness, so that a coloured logo keeps its shape.
        val light = (Color.red(p) * 299 + Color.green(p) * 587 + Color.blue(p) * 114) / 1000
        if (light < 150) {
            val i = 8 + y * rowBytes + x / 8
            out[i] = (out[i].toInt() or (0x80 shr (x % 8))).toByte()
        }
    }
    return out
}
