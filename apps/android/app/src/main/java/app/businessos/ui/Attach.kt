package app.businessos.ui

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.result.contract.ActivityResultContracts.PickVisualMedia.ImageOnly
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import app.businessos.R
import app.businessos.device.photo
import app.businessos.device.smallPicture
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.bos_core.Attachment

/** Photos of papers that belong to a record. They are kept inside the encrypted database and its backup. */
@Composable
fun Attachments(entity: String, id: String) {
    val app = LocalApp.current
    val context = LocalContext.current
    val action = rememberAction()
    val state by rememberLoad(entity, id) { read { attachments(entity, id) } }
    var showing by remember { mutableStateOf<Attachment?>(null) }
    val pick = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri ->
        if (uri != null) action.run {
            val photo = withContext(Dispatchers.IO) { photo(context, uri) }
            val name = nowText(context)
            app.write { attach(entity, id, name, photo) }
        }
    }
    val rows = (state as? Load.Ready)?.value.orEmpty()
    Section(stringResource(R.string.photos))
    ErrorBox(action.error)
    if (rows.isNotEmpty()) Panel { for (a in rows) MenuRow(a.name) { showing = a } }
    SecondButton(stringResource(R.string.add_photo), Modifier.fillMaxWidth(), !action.busy) {
        action.run { pick.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly)) }
    }
    showing?.let { a -> PhotoDialog(a) { showing = null } }
}

@Composable
private fun PhotoDialog(a: Attachment, onClose: () -> Unit) {
    val app = LocalApp.current
    val state by rememberLoad(a.id) { read { attachment(a.id) }.let { b -> withContext(Dispatchers.Default) { smallPicture(b, 1600) } } }
    Ask(a.name, stringResource(R.string.remove), onClose, onYes = { app.write { removeAttachment(a.id) } }) {
        Loaded(state) { picture ->
            if (picture != null) Image(picture.asImageBitmap(), a.name, Modifier.fillMaxWidth(), contentScale = ContentScale.FillWidth)
        }
    }
}
