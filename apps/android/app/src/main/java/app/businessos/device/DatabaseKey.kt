package app.businessos.device

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import java.io.File
import java.io.FileOutputStream
import java.security.KeyStore
import java.security.SecureRandom
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import uniffi.bos_core.CoreException

private const val ALIAS = "business-db"
private const val TRANSFORM = "AES/GCM/NoPadding"
private const val IV_SIZE = 12

/**
 * The random key of the database. It is stored encrypted by a key that never leaves the
 * phone's secure hardware, so a copied database file cannot be read.
 */
fun databaseKey(context: Context, databaseExists: Boolean): ByteArray {
    val file = File(context.noBackupFilesDir, "db.key")
    if (file.exists()) {
        val bytes = file.readBytes()
        val cipher = Cipher.getInstance(TRANSFORM)
        cipher.init(Cipher.DECRYPT_MODE, wrappingKey(), GCMParameterSpec(128, bytes, 0, IV_SIZE))
        return cipher.doFinal(bytes, IV_SIZE, bytes.size - IV_SIZE)
    }
    // Never make a new key for old data: it could not open it.
    if (databaseExists) throw CoreException.Failed("cannot_open", "")
    val key = ByteArray(32).also(SecureRandom()::nextBytes)
    val cipher = Cipher.getInstance(TRANSFORM)
    cipher.init(Cipher.ENCRYPT_MODE, wrappingKey())
    val part = File(file.path + ".part")
    FileOutputStream(part).use {
        it.write(cipher.iv + cipher.doFinal(key))
        it.fd.sync()
    }
    check(part.renameTo(file)) { "key file" }
    return key
}

private fun wrappingKey(): SecretKey {
    val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
    (store.getKey(ALIAS, null) as? SecretKey)?.let { return it }
    val spec = KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
        .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
        .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
        .setKeySize(256)
        .build()
    return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
        .apply { init(spec) }.generateKey()
}
