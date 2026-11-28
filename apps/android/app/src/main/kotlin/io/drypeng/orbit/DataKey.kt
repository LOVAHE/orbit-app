package io.drypeng.orbit

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.security.keystore.StrongBoxUnavailableException
import android.util.AtomicFile
import java.io.File
import java.security.GeneralSecurityException
import java.security.KeyStore
import java.security.SecureRandom
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

internal sealed interface KeyState {
    class Ready(val key: ByteArray) : KeyState

    data object Lost : KeyState
}

internal object DataKey {
    private const val STORE = "AndroidKeyStore"
    private const val ALIAS = "orbit.data"
    private const val TRANSFORMATION = "AES/GCM/NoPadding"
    private const val IV_SIZE = 12

    private fun file(context: Context) = File(context.noBackupFilesDir, "data.key")

    fun load(context: Context): KeyState {
        val file = file(context)
        val wrapping = keyStore().getKey(ALIAS, null) as? SecretKey
        if (wrapping != null && file.exists()) {
            try {
                return KeyState.Ready(unwrap(wrapping, AtomicFile(file).readFully()))
            } catch (_: GeneralSecurityException) {
            } catch (_: java.io.IOException) {
            }
        }
        if (hasData(Engine.dataDir(context))) return KeyState.Lost
        return KeyState.Ready(create(context))
    }

    fun erase(context: Context) {
        Engine.dataDir(context).deleteRecursively()
        file(context).delete()
        keyStore().deleteEntry(ALIAS)
    }

    private fun hasData(dir: File): Boolean =
        File(dir, "state.json").exists() || !File(dir, "versions").list().isNullOrEmpty()

    private fun create(context: Context): ByteArray {
        val store = keyStore()
        store.deleteEntry(ALIAS)
        val wrapping = generate(strongBox = true) ?: generate(strongBox = false)
            ?: throw GeneralSecurityException("no key")
        val key = ByteArray(32).also { SecureRandom().nextBytes(it) }
        val cipher = Cipher.getInstance(TRANSFORMATION)
        cipher.init(Cipher.ENCRYPT_MODE, wrapping)
        val sealed = cipher.iv + cipher.doFinal(key)
        val target = AtomicFile(file(context))
        val out = target.startWrite()
        try {
            out.write(sealed)
            target.finishWrite(out)
        } catch (e: java.io.IOException) {
            target.failWrite(out)
            throw e
        }
        return key
    }

    private fun unwrap(wrapping: SecretKey, sealed: ByteArray): ByteArray {
        if (sealed.size <= IV_SIZE) throw GeneralSecurityException("short")
        val cipher = Cipher.getInstance(TRANSFORMATION)
        cipher.init(Cipher.DECRYPT_MODE, wrapping, GCMParameterSpec(128, sealed, 0, IV_SIZE))
        val key = cipher.doFinal(sealed, IV_SIZE, sealed.size - IV_SIZE)
        if (key.size != 32) throw GeneralSecurityException("size")
        return key
    }

    private fun generate(strongBox: Boolean): SecretKey? {
        val spec = KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256)
            .setUserAuthenticationRequired(false)
            .setIsStrongBoxBacked(strongBox)
            .build()
        return try {
            KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, STORE).run {
                init(spec)
                generateKey()
            }
        } catch (_: StrongBoxUnavailableException) {
            null
        } catch (e: GeneralSecurityException) {
            if (strongBox) null else throw e
        }
    }

    private fun keyStore(): KeyStore = KeyStore.getInstance(STORE).apply { load(null) }
}
