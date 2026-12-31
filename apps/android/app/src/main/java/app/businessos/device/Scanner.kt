package app.businessos.device

import android.Manifest
import android.content.pm.PackageManager
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.camera.core.CameraSelector
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.ImageProxy
import androidx.camera.core.Preview
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.view.PreviewView
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.LocalLifecycleOwner
import app.businessos.R
import app.businessos.ui.Muted
import com.google.zxing.BinaryBitmap
import com.google.zxing.DecodeHintType
import com.google.zxing.MultiFormatReader
import com.google.zxing.NotFoundException
import com.google.zxing.PlanarYUVLuminanceSource
import com.google.zxing.common.HybridBinarizer
import java.util.concurrent.Executors
import kotlinx.coroutines.launch

/** Reads one barcode with the camera. Typing the number always works too. */
@Composable
fun Scanner(onClose: () -> Unit, onCode: (String) -> Unit) {
    val context = LocalContext.current
    fun allowed() = ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED
    var granted by remember { mutableStateOf(allowed()) }
    var problem by remember { mutableStateOf(!context.packageManager.hasSystemFeature(PackageManager.FEATURE_CAMERA_ANY)) }
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {
        granted = it
        if (!it) problem = true
    }
    LaunchedEffect(Unit) { if (!granted && !problem) ask.launch(Manifest.permission.CAMERA) }
    AlertDialog(
        onDismissRequest = onClose,
        title = { Text(stringResource(R.string.scan_barcode)) },
        text = {
            when {
                problem -> Text(stringResource(R.string.no_camera))
                granted -> Column {
                    Camera({ problem = true }) {
                        onClose()
                        onCode(it)
                    }
                    Muted(stringResource(R.string.scan_help))
                }
            }
        },
        confirmButton = { TextButton(onClose) { Text(stringResource(R.string.close)) } },
    )
}

@Composable
private fun Camera(onProblem: () -> Unit, onCode: (String) -> Unit) {
    val context = LocalContext.current
    val owner = LocalLifecycleOwner.current
    val view = remember { PreviewView(context) }
    DisposableEffect(owner) {
        val worker = Executors.newSingleThreadExecutor()
        val main = ContextCompat.getMainExecutor(context)
        val future = ProcessCameraProvider.getInstance(context)
        var closed = false
        future.addListener({
            if (closed) return@addListener
            try {
                val preview = Preview.Builder().build().apply { surfaceProvider = view.surfaceProvider }
                val analysis = ImageAnalysis.Builder().build()
                val reader = BarcodeReader()
                analysis.setAnalyzer(worker) { image ->
                    val code = image.use(reader::read) ?: return@setAnalyzer
                    main.execute {
                        if (!closed) {
                            closed = true
                            onCode(code)
                        }
                    }
                }
                future.get().bindToLifecycle(owner, CameraSelector.DEFAULT_BACK_CAMERA, preview, analysis)
            } catch (_: Exception) {
                onProblem()
            }
        }, main)
        onDispose {
            closed = true
            if (future.isDone && !future.isCancelled) try {
                future.get().unbindAll()
            } catch (_: Exception) {
                // The camera never started, so there is nothing to stop.
            }
            worker.shutdown()
        }
    }
    // The camera picture is larger than its box. Without the clip it covers the texts.
    AndroidView({ view }, Modifier.fillMaxWidth().height(280.dp).clipToBounds())
}

/** Finds a barcode or QR code in the brightness part of a camera picture. */
class BarcodeReader {
    private val reader = MultiFormatReader().apply { setHints(mapOf(DecodeHintType.TRY_HARDER to true)) }

    fun read(image: ImageProxy): String? {
        val plane = image.planes[0]
        val bytes = ByteArray(plane.buffer.remaining()).also(plane.buffer::get)
        return read(bytes, plane.rowStride, image.width, image.height)
    }

    /** A phone held upright gives a sideways picture, so both directions are tried. */
    fun read(bytes: ByteArray, stride: Int, width: Int, height: Int): String? =
        decode(PlanarYUVLuminanceSource(bytes, stride, height, 0, 0, width, height, false))
            ?: decode(turn(bytes, stride, width, height))

    private fun turn(b: ByteArray, stride: Int, width: Int, height: Int): PlanarYUVLuminanceSource {
        val out = ByteArray(width * height)
        for (y in 0 until height) for (x in 0 until width) out[x * height + height - 1 - y] = b[y * stride + x]
        return PlanarYUVLuminanceSource(out, height, width, 0, 0, height, width, false)
    }

    private fun decode(source: PlanarYUVLuminanceSource): String? = try {
        reader.decodeWithState(BinaryBitmap(HybridBinarizer(source))).text
    } catch (_: NotFoundException) {
        null
    } finally {
        reader.reset()
    }
}
