package com.wcmusic.app

import android.Manifest
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.provider.Settings
import android.view.MotionEvent
import android.content.pm.PackageManager
import androidx.core.content.ContextCompat
import com.ryanheise.audioservice.AudioServiceActivity
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.plugin.common.MethodChannel

class MainActivity : AudioServiceActivity() {
    private var touchCount = 0

    override fun onResume() {
        super.onResume()
        touchCount = 0
        DiagnosticLog.record(this, "Activity 前台")
    }

    override fun onPause() {
        DiagnosticLog.record(this, "Activity 后台")
        super.onPause()
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        DiagnosticLog.record(this, "窗口焦点=$hasFocus")
    }

    override fun dispatchTouchEvent(event: MotionEvent): Boolean {
        val action = event.actionMasked
        val handled = super.dispatchTouchEvent(event)
        if (action == MotionEvent.ACTION_DOWN && touchCount <= 8) touchCount++
        if (touchCount <= 8 && (action == MotionEvent.ACTION_DOWN ||
                action == MotionEvent.ACTION_UP || action == MotionEvent.ACTION_CANCEL)) {
            DiagnosticLog.record(this, "Android ${MotionEvent.actionToString(action)} handled=$handled flags=${event.flags}")
        }
        return handled
    }

    private val channelName = "wcmusic/lyrics_overlay"
    private var lyricsEnabled = false

    companion object {
        private var overlayChannel: MethodChannel? = null

        fun notifyOverlay(method: String, arguments: Map<String, Any>) {
            overlayChannel?.invokeMethod(method, arguments)
        }
    }

    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)
        if (!flutterEngine.plugins.has(MixPlayer::class.java)) flutterEngine.plugins.add(MixPlayer())
        DavVault(this).register(MethodChannel(flutterEngine.dartExecutor.binaryMessenger, "wcmusic/dav"))
        DiagnosticLog.startup(this)
        MethodChannel(flutterEngine.dartExecutor.binaryMessenger, "wcmusic/diagnostics")
            .setMethodCallHandler { call, result ->
                when (call.method) {
                    "record" -> {
                        DiagnosticLog.record(this, call.arguments as String)
                        result.success(null)
                    }
                    "share" -> DiagnosticLog.share(this) { result.success(it) }
                    else -> result.notImplemented()
                }
            }
        overlayChannel = MethodChannel(flutterEngine.dartExecutor.binaryMessenger, channelName)
        overlayChannel!!
            .setMethodCallHandler { call, result ->
                when (call.method) {
                    "setEnabled" -> {
                        val enabled = call.argument<Boolean>("enabled") == true
                        val succeeded = setLyricsEnabled(enabled)
                        if (succeeded) lyricsEnabled = enabled
                        result.success(succeeded)
                    }
                    "update" -> {
                        updateLyrics(
                            call.argument<String>("title").orEmpty(),
                            call.argument<String>("currentLine").orEmpty(),
                            call.argument<String>("currentOriginalLine").orEmpty(),
                            call.argument<String>("currentTranslation").orEmpty(),
                            call.argument<String>("nextLine").orEmpty(),
                            call.argument<ArrayList<String>>("lines") ?: arrayListOf(),
                            call.argument<Int>("currentIndex") ?: -1,
                            (call.argument<Number>("lineProgress")?.toDouble() ?: 0.0),
                        )
                        result.success(null)
                    }
                    "setStyle" -> {
                        updateLyricsStyle(call.arguments as? Map<*, *> ?: emptyMap<Any, Any>())
                        result.success(null)
                    }
                    else -> result.notImplemented()
                }
            }
    }

    private fun setLyricsEnabled(enabled: Boolean): Boolean {
        if (!enabled) {
            stopService(Intent(this, LyricsOverlayService::class.java))
            return true
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M && !Settings.canDrawOverlays(this)) {
            startActivity(
                Intent(
                    Settings.ACTION_MANAGE_OVERLAY_PERMISSION,
                    Uri.parse("package:$packageName"),
                ),
            )
            return false
        }
        requestNotificationPermissionIfNeeded()
        val intent = Intent(this, LyricsOverlayService::class.java).apply {
            action = LyricsOverlayService.ACTION_SHOW
        }
        ContextCompat.startForegroundService(this, intent)
        return true
    }

    private fun requestNotificationPermissionIfNeeded() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return
        if (ContextCompat.checkSelfPermission(
                this,
                Manifest.permission.POST_NOTIFICATIONS,
            ) == PackageManager.PERMISSION_GRANTED
        ) return
        requestPermissions(
            arrayOf(Manifest.permission.POST_NOTIFICATIONS),
            3013,
        )
    }

    private fun updateLyrics(
        title: String,
        currentLine: String,
        currentOriginalLine: String,
        currentTranslation: String,
        nextLine: String,
        lines: ArrayList<String>,
        currentIndex: Int,
        lineProgress: Double,
    ) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M && !Settings.canDrawOverlays(this)) return
        ContextCompat.startForegroundService(this, Intent(this, LyricsOverlayService::class.java).apply {
            action = LyricsOverlayService.ACTION_UPDATE
            putExtra(LyricsOverlayService.EXTRA_TITLE, title)
            putExtra(LyricsOverlayService.EXTRA_CURRENT_LINE, currentLine)
            putExtra(LyricsOverlayService.EXTRA_CURRENT_ORIGINAL_LINE, currentOriginalLine)
            putExtra(LyricsOverlayService.EXTRA_CURRENT_TRANSLATION, currentTranslation)
            putExtra(LyricsOverlayService.EXTRA_NEXT_LINE, nextLine)
            putStringArrayListExtra(LyricsOverlayService.EXTRA_LINES, lines)
            putExtra(LyricsOverlayService.EXTRA_CURRENT_INDEX, currentIndex)
            putExtra(LyricsOverlayService.EXTRA_LINE_PROGRESS, lineProgress)
        })
    }

    private fun updateLyricsStyle(arguments: Map<*, *>) {
        if (!lyricsEnabled) return
        ContextCompat.startForegroundService(this, Intent(this, LyricsOverlayService::class.java).apply {
            action = LyricsOverlayService.ACTION_STYLE
            putExtra(LyricsOverlayService.EXTRA_FONT_FAMILY, arguments["fontFamily"] as? String)
            putExtra(LyricsOverlayService.EXTRA_FONT_SIZE, number(arguments["fontSize"], 24.0))
            putExtra(LyricsOverlayService.EXTRA_ALIGNMENT, arguments["align"] as? String)
            putExtra(LyricsOverlayService.EXTRA_TEXT_COLOR, number(arguments["textColor"], 0xFFF3F3F3.toDouble()).toLong())
            putExtra(LyricsOverlayService.EXTRA_BACKGROUND_COLOR, number(arguments["backgroundColor"], 0x00000000.toDouble()).toLong())
            putExtra(LyricsOverlayService.EXTRA_OPACITY, number(arguments["opacity"], 0.0))
            putExtra(LyricsOverlayService.EXTRA_CORNER_RADIUS, number(arguments["cornerRadius"], 0.0))
            putExtra(LyricsOverlayService.EXTRA_LOCKED, arguments["locked"] as? Boolean ?: true)
            val x = arguments["x"]
            val y = arguments["y"]
            if (x is Number && y is Number) {
                putExtra(LyricsOverlayService.EXTRA_POSITION_X, x.toDouble())
                putExtra(LyricsOverlayService.EXTRA_POSITION_Y, y.toDouble())
            }
        })
    }

    private fun number(value: Any?, fallback: Double): Double =
        (value as? Number)?.toDouble() ?: fallback
}
