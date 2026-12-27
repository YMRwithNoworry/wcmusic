package com.wcmusic.app

import android.app.Activity
import android.app.Notification
import android.app.NotificationManager
import android.content.ClipData
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.util.Log
import android.widget.Toast
import androidx.core.content.FileProvider
import java.io.File
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.concurrent.Executors

class LogFileProvider : FileProvider()

internal object DiagnosticLog {
    private const val MAX_BYTES = 512 * 1024L
    private val writer = Executors.newSingleThreadExecutor()
    private val timestamp = SimpleDateFormat("yyyy-MM-dd HH:mm:ss.SSS Z", Locale.ROOT)

    fun record(context: Context, event: String) {
        val app = context.applicationContext
        val time = Date()
        writer.execute {
            try {
                val file = File(app.filesDir, "WCMusic.log")
                if (file.length() >= MAX_BYTES) {
                    check(file.renameTo(File(app.filesDir, "WCMusic.previous.log")))
                }
                file.appendText("${timestamp.format(time)} ${event.take(512)}\n")
            } catch (error: Exception) {
                Log.w("WCMusic", "日志写入失败", error)
            }
        }
    }

    fun startup(context: Context) {
        val version = context.packageManager.getPackageInfo(context.packageName, 0).versionName
        record(context, "启动 WCMusic $version Android ${Build.VERSION.RELEASE} API ${Build.VERSION.SDK_INT} " +
            "${Build.MANUFACTURER} ${Build.MODEL} ${Build.DISPLAY}")
    }

    // 和写入共用队列，确保分享的快照包含点击之前的事件。
    fun share(activity: Activity, done: (Boolean) -> Unit) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M) {
            runCatching {
                val manager = activity.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
                val media = manager.activeNotifications.any {
                    it.notification.extras.containsKey(Notification.EXTRA_MEDIA_SESSION)
                }
                record(activity, "导出时存在绑定媒体会话的通知=$media")
            }.onFailure { record(activity, "查询媒体通知失败 ${it.javaClass.simpleName}") }
        }
        writer.execute {
            val intent = runCatching {
                val dir = File(activity.cacheDir, "shared-logs")
                dir.mkdirs()
                dir.listFiles()?.sortedByDescending { it.lastModified() }?.drop(2)?.forEach { it.delete() }
                val snapshot = File.createTempFile("WCMusic-", ".txt", dir)
                snapshot.outputStream().use { output ->
                    for (name in listOf("WCMusic.previous.log", "WCMusic.log")) {
                        val file = File(activity.filesDir, name)
                        if (file.exists()) file.inputStream().use { it.copyTo(output) }
                    }
                }
                check(snapshot.length() > 0)
                val uri = FileProvider.getUriForFile(activity, "${activity.packageName}.logs", snapshot)
                val send = Intent(Intent.ACTION_SEND).apply {
                    // 作为文件发送，避免聊天应用把 text/plain 当成纯文字消息。
                    type = "application/octet-stream"
                    putExtra(Intent.EXTRA_STREAM, uri)
                    clipData = ClipData.newRawUri("WCMusic", uri)
                    addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                }
                Intent.createChooser(send, activity.getString(R.string.share_log))
            }
            activity.runOnUiThread {
                if (activity.isFinishing || activity.isDestroyed) {
                    done(false)
                    return@runOnUiThread
                }
                val opened = runCatching { activity.startActivity(intent.getOrThrow()) }
                done(opened.isSuccess)
            }
        }
    }
}

// 桌面快捷方式独立于 Flutter，主界面无法响应触摸时也能导出。
class ShareLogActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        DiagnosticLog.share(this) { opened ->
            if (!opened) {
                Toast.makeText(this, "无法分享日志，请先打开 WCMusic 后重试", Toast.LENGTH_LONG).show()
            }
            finish()
        }
    }
}
