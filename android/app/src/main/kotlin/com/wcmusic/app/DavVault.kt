package com.wcmusic.app

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import io.flutter.plugin.common.MethodChannel
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

internal class DavVault(context: Context) {
    private val prefs = context.getSharedPreferences("dav", Context.MODE_PRIVATE)
    private val alias = "wcmusic.dav"

    private fun key(): SecretKey {
        val vault = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        return vault.getKey(alias, null) as? SecretKey ?: KeyGenerator
            .getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").run {
                init(KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                    .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                    .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE).build())
                generateKey()
            }
    }

    fun register(channel: MethodChannel) {
        channel.setMethodCallHandler { call, result ->
            try {
                val id = requireNotNull(call.argument<String>("id"))
                val cipher = Cipher.getInstance("AES/GCM/NoPadding")
                when (call.method) {
                    "save" -> {
                        cipher.init(Cipher.ENCRYPT_MODE, key())
                        cipher.updateAAD(id.toByteArray())
                        val bytes = cipher.iv + cipher.doFinal(requireNotNull(call.argument<String>("password")).toByteArray())
                        check(prefs.edit().putString(id, Base64.encodeToString(bytes, Base64.NO_WRAP)).commit())
                        result.success(null)
                    }
                    "read" -> result.success(prefs.getString(id, null)?.let {
                        val bytes = Base64.decode(it, Base64.NO_WRAP)
                        cipher.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, bytes, 0, 12))
                        cipher.updateAAD(id.toByteArray())
                        String(cipher.doFinal(bytes, 12, bytes.size - 12), Charsets.UTF_8)
                    } ?: "")
                    "delete" -> {
                        check(prefs.edit().remove(id).commit())
                        result.success(null)
                    }
                    else -> result.notImplemented()
                }
            } catch (_: Exception) {
                result.error("vault", "无法访问系统凭据，请重新输入密码", null)
            }
        }
    }
}