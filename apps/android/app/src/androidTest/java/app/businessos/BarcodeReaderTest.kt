package app.businessos

import app.businessos.device.BarcodeReader
import com.google.zxing.BarcodeFormat
import com.google.zxing.MultiFormatWriter
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** Reads drawn codes. Focus, light and distance need a real phone. */
class BarcodeReaderTest {
    private val width = 640
    private val height = 480
    private val stride = 704 // Cameras add unused bytes after each row.

    /** A grey picture with a code in the middle, like a camera picture. */
    private fun picture(text: String, format: BarcodeFormat, sideways: Boolean): ByteArray {
        val code = MultiFormatWriter().encode(text, format, 380, 200)
        val out = ByteArray(stride * height) { 200.toByte() }
        for (y in 0 until code.height) for (x in 0 until code.width) {
            val (px, py) = if (sideways) 200 + y to 50 + x else 130 + x to 140 + y
            out[py * stride + px] = if (code[x, y]) 40 else 200.toByte()
        }
        return out
    }

    @Test
    fun readsTheCodesFoundOnProducts() {
        val reader = BarcodeReader()
        for ((format, text) in listOf(
            BarcodeFormat.EAN_13 to "8901234567890",
            BarcodeFormat.EAN_8 to "96385074",
            BarcodeFormat.CODE_128 to "BOS-1024",
            BarcodeFormat.QR_CODE to "8901234567890",
        )) for (sideways in listOf(false, true)) {
            assertEquals("$format sideways=$sideways", text, reader.read(picture(text, format, sideways), stride, width, height))
        }
    }

    @Test
    fun anEmptyPictureGivesNothing() {
        assertNull(BarcodeReader().read(ByteArray(stride * height) { 200.toByte() }, stride, width, height))
    }
}
