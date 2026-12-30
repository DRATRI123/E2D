package app.businessos.device

import android.annotation.SuppressLint
import android.bluetooth.BluetoothDevice
import android.bluetooth.BluetoothManager
import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import java.io.ByteArrayOutputStream
import java.util.UUID

/** Serial port profile: how 58 mm and 80 mm Bluetooth receipt printers talk. */
private val SERIAL = UUID.fromString("00001101-0000-1000-8000-00805F9B34FB")

/** Paired devices, or null when Bluetooth is missing or switched off. */
@SuppressLint("MissingPermission") // The screen asks for the permission first.
fun pairedDevices(context: Context): List<BluetoothDevice>? {
    val adapter = context.getSystemService(BluetoothManager::class.java)?.adapter ?: return null
    return if (adapter.isEnabled) adapter.bondedDevices.sortedBy { it.name.orEmpty() } else null
}

/** Prints plain English as text and [hindi] as a picture, because most printers have no Hindi letters. */
@SuppressLint("MissingPermission")
fun printTest(device: BluetoothDevice, english: String, hindi: String) {
    device.createRfcommSocketToServiceRecord(SERIAL).use { socket ->
        socket.connect()
        val out = socket.outputStream
        out.write(testReceipt(english, hindi))
        out.flush()
        // Closing at once cuts off slow printers.
        Thread.sleep(1500)
    }
}

fun testReceipt(english: String, hindi: String): ByteArray = ByteArrayOutputStream().apply {
    write(byteArrayOf(0x1B, 0x40)) // reset
    write(byteArrayOf(0x1B, 0x61, 1)) // centre
    write("$english\n".toByteArray(Charsets.US_ASCII))
    write(picture(textBitmap(hindi, 384)))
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

/** ESC/POS raster picture: one bit per dot, dark dots are 1. */
private fun picture(b: Bitmap): ByteArray {
    val rowBytes = b.width / 8
    val out = ByteArray(8 + rowBytes * b.height)
    byteArrayOf(
        0x1D, 0x76, 0x30, 0, rowBytes.toByte(), (rowBytes shr 8).toByte(),
        b.height.toByte(), (b.height shr 8).toByte(),
    ).copyInto(out)
    for (y in 0 until b.height) for (x in 0 until rowBytes * 8) {
        if (Color.red(b.getPixel(x, y)) < 128) {
            val i = 8 + y * rowBytes + x / 8
            out[i] = (out[i].toInt() or (0x80 shr (x % 8))).toByte()
        }
    }
    return out
}
