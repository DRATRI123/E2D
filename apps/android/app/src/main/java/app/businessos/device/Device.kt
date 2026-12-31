package app.businessos.device

import android.Manifest
import android.annotation.SuppressLint
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.ContextWrapper
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.provider.OpenableColumns
import android.text.format.DateFormat
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.result.contract.ActivityResultContracts.PickVisualMedia.ImageOnly
import androidx.appcompat.app.AppCompatDelegate
import androidx.biometric.BiometricManager
import androidx.biometric.BiometricManager.Authenticators.BIOMETRIC_STRONG
import androidx.biometric.BiometricPrompt
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import androidx.core.content.ContextCompat
import androidx.core.os.LocaleListCompat
import androidx.fragment.app.FragmentActivity
import app.businessos.BuildConfig
import app.businessos.R
import app.businessos.ui.input
import java.io.File
import java.io.IOException
import java.util.Date
import kotlinx.coroutines.launch

/*
 * Everything that the screens need from the phone itself. The desktop app compiles the same
 * screens with its own files in place of this folder, so a new function here is needed there too.
 */

typealias Device = Context

/** A file or folder that the user picked. */
typealias Place = Uri

const val VERSION: String = BuildConfig.VERSION_NAME

/** Scan buttons are shown only where there can be a camera. */
const val CAN_SCAN = true

@Composable
fun device(): Device = LocalContext.current

@Composable
fun language(): String = LocalConfiguration.current.locales[0].language

fun chooseLanguage(@Suppress("unused") device: Device, code: String) = AppCompatDelegate.setApplicationLocales(LocaleListCompat.forLanguageTags(code))

/** Day and time, short, as the phone is set. */
fun Device.dayAndTime(ms: Long): String = Date(ms).let { DateFormat.getDateFormat(this).format(it) + " " + DateFormat.getTimeFormat(this).format(it) }

val deviceName: String get() = Build.MODEL

fun Device.licences(): String = assets.open("licences.txt").bufferedReader().use { it.readText() }

/** Dots across a page that fills the screen. */
@Composable
fun pageDots(): Int = LocalResources.current.displayMetrics.widthPixels.coerceIn(720, 1440)

@Composable
fun OnBack(enabled: Boolean = true, onBack: () -> Unit) = BackHandler(enabled, onBack)

// -------------------------------------------------------------------- files and folders

/** True when the phone has no program that can pick a file. */
fun noPicker(e: Throwable): Boolean = e is ActivityNotFoundException

/** Lets the user pick any file. The result is a function that opens the picker. */
@Composable
fun rememberFilePicker(onPicked: (Place) -> Unit): () -> Unit {
    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { if (it != null) onPicked(it) }
    return { launcher.launch(arrayOf("*/*")) }
}

@Composable
fun rememberPicturePicker(onPicked: (Place) -> Unit): () -> Unit {
    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { if (it != null) onPicked(it) }
    return { launcher.launch(PickVisualMediaRequest(ImageOnly)) }
}

@Composable
fun rememberFolderPicker(onPicked: (Place) -> Unit): () -> Unit {
    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocumentTree()) { if (it != null) onPicked(it) }
    return { launcher.launch(null) }
}

/** Asks where a new file with the given name should go. Null when the user went back. */
@Composable
fun rememberSavePlace(onPlace: (Place?) -> Unit): (String) -> Unit {
    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("application/octet-stream"), onPlace)
    return { launcher.launch(it) }
}

fun Device.nameOf(place: Place): String? =
    contentResolver.query(place, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { if (it.moveToFirst()) it.getString(0) else null }

/** Copies a picked file into the app. */
fun Device.copyIn(place: Place, name: String): File {
    val file = File(cacheDir, name)
    val input = contentResolver.openInputStream(place) ?: throw java.io.IOException("no data")
    input.use { from -> file.outputStream().use { from.copyTo(it) } }
    return file
}

/** The last part of the folder address is readable for the usual storage places. */
fun folderName(folder: String): String = Uri.decode(folder).substringAfterLast('/').substringAfterLast(':')

// -------------------------------------------------------------------- fingerprint

private tailrec fun Context.activity(): FragmentActivity? = when (this) {
    is FragmentActivity -> this
    is ContextWrapper -> baseContext.activity()
    else -> null
}

fun fingerprintReady(device: Device) =
    BiometricManager.from(device).canAuthenticate(BIOMETRIC_STRONG) == BiometricManager.BIOMETRIC_SUCCESS

fun askFingerprint(device: Device, onOk: () -> Unit) {
    val activity = device.activity() ?: return
    val callback = object : BiometricPrompt.AuthenticationCallback() {
        override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) = onOk()
    }
    BiometricPrompt(activity, ContextCompat.getMainExecutor(device), callback).authenticate(
        BiometricPrompt.PromptInfo.Builder()
            .setTitle(device.getString(R.string.unlock))
            .setNegativeButtonText(device.getString(R.string.use_pin))
            .setAllowedAuthenticators(BIOMETRIC_STRONG)
            .build(),
    )
}

// -------------------------------------------------------------------- receipt printers

class ReceiptPrinter(val address: String, val name: String)

/** Whether the app may look for printers. [ask] is null when there is nothing to ask. */
class PrinterAccess(val granted: Boolean, val denied: Boolean, val ask: (() -> Unit)?)

@Composable
fun printerAccess(): PrinterAccess {
    val context = LocalContext.current
    var asked by remember { mutableStateOf(false) }
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) return PrinterAccess(granted = true, denied = false, ask = null)
    var granted by remember {
        mutableStateOf(ContextCompat.checkSelfPermission(context, Manifest.permission.BLUETOOTH_CONNECT) == PackageManager.PERMISSION_GRANTED)
    }
    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {
        granted = it
        asked = true
    }
    return PrinterAccess(granted, asked && !granted) { launcher.launch(Manifest.permission.BLUETOOTH_CONNECT) }
}

/** Printers that the phone knows, or null when Bluetooth is missing or switched off. */
@SuppressLint("MissingPermission") // The screen asks for the permission first.
fun receiptPrinters(device: Device): List<ReceiptPrinter>? =
    pairedDevices(device)?.map { ReceiptPrinter(it.address, it.name ?: it.address) }
