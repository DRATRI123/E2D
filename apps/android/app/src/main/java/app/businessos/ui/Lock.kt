package app.businessos.ui

import android.content.Context
import android.content.ContextWrapper
import androidx.biometric.BiometricManager
import androidx.biometric.BiometricManager.Authenticators.BIOMETRIC_STRONG
import androidx.biometric.BiometricPrompt
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.input.clearText
import androidx.compose.material3.OutlinedSecureTextField
import androidx.core.content.ContextCompat
import androidx.fragment.app.FragmentActivity
import app.businessos.R
import uniffi.bos_core.CoreException

/** The PIN is kept out of saved screen state and out of the keyboard's word list. */
@Composable
private fun PinField(state: TextFieldState, label: String) = OutlinedSecureTextField(
    state = state,
    label = { Text(label) },
    inputTransformation = { if (length > 8 || !asCharSequence().all(Char::isDigit)) revertAllChanges() },
    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.NumberPassword),
    modifier = Modifier.fillMaxWidth(),
)

private tailrec fun Context.activity(): FragmentActivity? = when (this) {
    is FragmentActivity -> this
    is ContextWrapper -> baseContext.activity()
    else -> null
}

private fun fingerprintReady(context: Context) =
    BiometricManager.from(context).canAuthenticate(BIOMETRIC_STRONG) == BiometricManager.BIOMETRIC_SUCCESS

private fun askFingerprint(context: Context, onOk: () -> Unit) {
    val activity = context.activity() ?: return
    val callback = object : BiometricPrompt.AuthenticationCallback() {
        override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) = onOk()
    }
    BiometricPrompt(activity, ContextCompat.getMainExecutor(context), callback).authenticate(
        BiometricPrompt.PromptInfo.Builder()
            .setTitle(context.getString(R.string.unlock))
            .setNegativeButtonText(context.getString(R.string.use_pin))
            .setAllowedAuthenticators(BIOMETRIC_STRONG)
            .build(),
    )
}

@Composable
fun LockScreen() {
    val app = LocalApp.current
    val context = LocalContext.current
    val action = rememberAction()
    val pin = remember { TextFieldState() }
    var finger by remember { mutableStateOf(false) }
    val ask = { askFingerprint(context) { app.unlocked = true } }
    LaunchedEffect(Unit) {
        finger = app.read { setting("biometric") } == "1" && fingerprintReady(context)
        if (finger) ask()
    }
    FormScreen(stringResource(R.string.app_name), null) {
        Text(stringResource(R.string.enter_pin), style = MaterialTheme.typography.titleLarge)
        PinField(pin, stringResource(R.string.pin))
        ErrorBox(action.error)
        MainButton(stringResource(R.string.unlock), action, enabled = pin.text.length >= 4) {
            action.run {
                val typed = pin.text.toString()
                pin.clearText()
                app.read { checkPin(typed) }
                app.unlocked = true
            }
        }
        if (finger) SecondButton(stringResource(R.string.use_fingerprint), onClick = ask)
    }
}

@Composable
fun LockSettings(onBack: () -> Unit) {
    val app = LocalApp.current
    val context = LocalContext.current
    val action = rememberAction()
    val current = remember { TextFieldState() }
    val new = remember { TextFieldState() }
    val again = remember { TextFieldState() }
    val finger by rememberLoad { read { setting("biometric") } == "1" }
    fun save(pin: String) = action.run {
        if (pin.isNotEmpty() && pin != again.text.toString()) throw CoreException.Failed("bad_pin", "")
        // Unlock first: otherwise the new lock would close this screen at once.
        app.unlocked = true
        app.write { setPin(current.text.toString(), pin) }
        onBack()
    }
    FormScreen(stringResource(R.string.app_lock), onBack) {
        Text(stringResource(R.string.app_lock_text))
        if (app.hasPin) PinField(current, stringResource(R.string.current_pin))
        PinField(new, stringResource(R.string.new_pin))
        PinField(again, stringResource(R.string.new_pin_again))
        ErrorBox(action.error)
        MainButton(stringResource(R.string.save), action, enabled = new.text.isNotEmpty()) { save(new.text.toString()) }
        if (app.hasPin) {
            SecondButton(stringResource(R.string.lock_off), Modifier.fillMaxWidth()) { save("") }
            if (fingerprintReady(context)) SwitchRow(stringResource(R.string.use_fingerprint), (finger as? Load.Ready)?.value == true) { on ->
                val store = { action.run { app.write { setSetting("biometric", if (on) "1" else "0") } } }
                // Turning it on needs a real fingerprint, so another person cannot do it by accident.
                if (on) askFingerprint(context, store) else store()
            }
        }
    }
}
