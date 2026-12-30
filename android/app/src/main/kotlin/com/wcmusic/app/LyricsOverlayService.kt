package com.wcmusic.app

import android.annotation.SuppressLint
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.os.Build
import android.os.IBinder
import android.provider.Settings
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.WindowManager
import androidx.core.app.NotificationCompat
import kotlin.math.max

class LyricsOverlayService : Service() {
    companion object {
        const val ACTION_SHOW = "com.wcmusic.app.lyrics.SHOW"
        const val ACTION_UPDATE = "com.wcmusic.app.lyrics.UPDATE"
        const val ACTION_STYLE = "com.wcmusic.app.lyrics.STYLE"
        const val ACTION_HIDE = "com.wcmusic.app.lyrics.HIDE"
        const val EXTRA_TITLE = "title"
        const val EXTRA_CURRENT_LINE = "currentLine"
        const val EXTRA_CURRENT_ORIGINAL_LINE = "currentOriginalLine"
        const val EXTRA_CURRENT_TRANSLATION = "currentTranslation"
        const val EXTRA_NEXT_LINE = "nextLine"
        const val EXTRA_LINES = "lines"
        const val EXTRA_CURRENT_INDEX = "currentIndex"
        const val EXTRA_LINE_PROGRESS = "lineProgress"
        const val EXTRA_FONT_FAMILY = "fontFamily"
        const val EXTRA_FONT_SIZE = "fontSize"
        const val EXTRA_ALIGNMENT = "alignment"
        const val EXTRA_TEXT_COLOR = "textColor"
        const val EXTRA_BACKGROUND_COLOR = "backgroundColor"
        const val EXTRA_OPACITY = "opacity"
        const val EXTRA_CORNER_RADIUS = "cornerRadius"
        const val EXTRA_LOCKED = "locked"
        const val EXTRA_POSITION_X = "positionX"
        const val EXTRA_POSITION_Y = "positionY"

        private const val CHANNEL_ID = "wcmusic_lyrics"
        private const val NOTIFICATION_ID = 3012
    }

    private lateinit var windowManager: WindowManager
    private var overlayView: LyricsOverlayView? = null
    private var layoutParams: WindowManager.LayoutParams? = null
    private var style = OverlayStyle()
    private var pendingPosition: Pair<Double, Double>? = null
    private var foregroundStarted = false
    private var notificationTitle = "WCMusic"
    private var notificationCurrentLine = "歌词正在随音乐同步"
    private var notificationCurrentTranslation = ""
    private var notificationNextLine = ""

    override fun onCreate() {
        super.onCreate()
        windowManager = getSystemService(Context.WINDOW_SERVICE) as WindowManager
        createNotificationChannel()
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            ACTION_HIDE -> {
                removeOverlay()
                stopForeground(STOP_FOREGROUND_REMOVE)
                foregroundStarted = false
                stopSelf()
                return START_NOT_STICKY
            }
            ACTION_SHOW -> {
                startForegroundIfNeeded()
                showOverlay()
            }
            ACTION_STYLE -> {
                startForegroundIfNeeded()
                applyStyle(intent)
                showOverlay()
            }
            ACTION_UPDATE -> {
                notificationTitle = intent.getStringExtra(EXTRA_TITLE).orEmpty().ifBlank { "WCMusic" }
                notificationCurrentLine = intent.getStringExtra(EXTRA_CURRENT_LINE).orEmpty()
                    .ifBlank { "歌词正在随音乐同步" }
                notificationCurrentTranslation = intent.getStringExtra(EXTRA_CURRENT_TRANSLATION).orEmpty()
                notificationNextLine = intent.getStringExtra(EXTRA_NEXT_LINE).orEmpty()
                startForegroundIfNeeded()
                updateLockScreenNotification()
                showOverlay()
                val lines = intent.getStringArrayListExtra(EXTRA_LINES).orEmpty()
                val fallback = intent.getStringExtra(EXTRA_CURRENT_LINE).orEmpty()
                val originalLine = intent.getStringExtra(EXTRA_CURRENT_ORIGINAL_LINE).orEmpty()
                overlayView?.updateLyrics(
                    lines = if (lines.isEmpty() && fallback.isNotBlank()) listOf(fallback) else lines,
                    currentIndex = intent.getIntExtra(EXTRA_CURRENT_INDEX, -1),
                    lineProgress = intent.getDoubleExtra(EXTRA_LINE_PROGRESS, 0.0).toFloat(),
                    title = intent.getStringExtra(EXTRA_TITLE).orEmpty(),
                    currentLine = originalLine.ifBlank { fallback },
                    translation = intent.getStringExtra(EXTRA_CURRENT_TRANSLATION).orEmpty(),
                )
            }
            else -> return START_NOT_STICKY
        }
        return START_STICKY
    }

    override fun onDestroy() {
        removeOverlay()
        super.onDestroy()
    }

    private fun applyStyle(intent: Intent) {
        style = style.copy(
            fontFamily = intent.getStringExtra(EXTRA_FONT_FAMILY) ?: style.fontFamily,
            fontSize = intent.getDoubleExtra(EXTRA_FONT_SIZE, style.fontSize.toDouble()).toFloat(),
            alignment = intent.getStringExtra(EXTRA_ALIGNMENT) ?: style.alignment,
            textColor = intent.getLongExtra(EXTRA_TEXT_COLOR, style.textColor.toLong()).toInt(),
            backgroundColor = intent.getLongExtra(EXTRA_BACKGROUND_COLOR, style.backgroundColor.toLong()).toInt(),
            opacity = intent.getDoubleExtra(EXTRA_OPACITY, style.opacity.toDouble()).toFloat(),
            cornerRadius = intent.getDoubleExtra(EXTRA_CORNER_RADIUS, style.cornerRadius.toDouble()).toFloat(),
            locked = intent.getBooleanExtra(EXTRA_LOCKED, style.locked),
        )
        if (intent.hasExtra(EXTRA_POSITION_X) && intent.hasExtra(EXTRA_POSITION_Y)) {
            pendingPosition = intent.getDoubleExtra(EXTRA_POSITION_X, 0.0) to
                intent.getDoubleExtra(EXTRA_POSITION_Y, 0.0)
        }
        overlayView?.applyStyle(style)
        layoutParams?.let { params ->
            pendingPosition?.let { (x, y) ->
                params.x = x.toInt()
                params.y = y.toInt()
            }
            clampPosition(params)
            overlayView?.let { windowManager.updateViewLayout(it, params) }
        }
    }

    @SuppressLint("ClickableViewAccessibility")
    private fun showOverlay() {
        if (overlayView != null) {
            overlayView?.applyStyle(style)
            layoutParams?.let { params ->
                clampPosition(params)
                overlayView?.let { windowManager.updateViewLayout(it, params) }
            }
            return
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.M && !Settings.canDrawOverlays(this)) {
            stopSelf()
            return
        }
        val density = resources.displayMetrics.density
        val view = LyricsOverlayView(this, style)
        val type = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY
        } else {
            @Suppress("DEPRECATION")
            WindowManager.LayoutParams.TYPE_PHONE
        }
        val params = WindowManager.LayoutParams(
            (resources.displayMetrics.widthPixels * 0.94f).toInt()
                .coerceAtMost(resources.displayMetrics.widthPixels),
            (density * 128).toInt()
                .coerceAtMost(resources.displayMetrics.heightPixels),
            type,
            WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or
                WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN,
            android.graphics.PixelFormat.TRANSLUCENT,
        ).apply {
            gravity = Gravity.TOP or Gravity.START
            val saved = pendingPosition
            x = saved?.first?.toInt() ?: (resources.displayMetrics.widthPixels * 0.03f).toInt()
            y = saved?.second?.toInt()
                ?: (resources.displayMetrics.heightPixels - height - density * 48f).toInt()
        }
        clampPosition(params)
        var initialX = 0
        var initialY = 0
        var touchX = 0f
        var touchY = 0f
        view.setOnTouchListener { _, event ->
            if (style.locked) return@setOnTouchListener false
            when (event.actionMasked) {
                MotionEvent.ACTION_DOWN -> {
                    initialX = params.x
                    initialY = params.y
                    touchX = event.rawX
                    touchY = event.rawY
                    true
                }
                MotionEvent.ACTION_MOVE -> {
                    params.x = initialX + (event.rawX - touchX).toInt()
                    params.y = initialY + (event.rawY - touchY).toInt()
                    clampPosition(params)
                    windowManager.updateViewLayout(view, params)
                    true
                }
                MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
                    MainActivity.notifyOverlay(
                        "positionChanged",
                        mapOf("x" to params.x.toDouble(), "y" to params.y.toDouble()),
                    )
                    true
                }
                else -> true
            }
        }
        layoutParams = params
        overlayView = view
        windowManager.addView(view, params)
    }

    private fun removeOverlay() {
        overlayView?.let { view ->
            if (view.isAttachedToWindow) windowManager.removeView(view)
        }
        overlayView = null
        layoutParams = null
    }

    private fun clampPosition(params: WindowManager.LayoutParams) {
        val screenWidth = resources.displayMetrics.widthPixels
        val screenHeight = resources.displayMetrics.heightPixels
        params.x = params.x.coerceIn(0, (screenWidth - params.width).coerceAtLeast(0))
        params.y = params.y.coerceIn(0, (screenHeight - params.height).coerceAtLeast(0))
    }

    private fun createNotificationChannel() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
        val manager = getSystemService(NotificationManager::class.java)
        manager.createNotificationChannel(
            NotificationChannel(
                CHANNEL_ID,
                "悬浮窗歌词",
                NotificationManager.IMPORTANCE_LOW,
            ).apply {
                description = "保持 WCMusic 悬浮歌词运行"
                setShowBadge(false)
            },
        )
    }

    private fun startForegroundIfNeeded() {
        if (foregroundStarted) return
        startForeground(NOTIFICATION_ID, createNotification())
        foregroundStarted = true
    }

    private fun updateLockScreenNotification() {
        if (!foregroundStarted) return
        getSystemService(NotificationManager::class.java).notify(
            NOTIFICATION_ID,
            createNotification(),
        )
    }

    private fun createNotification(): Notification {
        val pendingIntent = PendingIntent.getActivity(
            this,
            0,
            Intent(this, MainActivity::class.java),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val lyricText = if (notificationCurrentTranslation.isNotBlank()) {
            "$notificationCurrentLine\n$notificationCurrentTranslation"
        } else if (notificationNextLine.isBlank()) {
            notificationCurrentLine
        } else {
            "$notificationCurrentLine\n$notificationNextLine"
        }
        return NotificationCompat.Builder(this, CHANNEL_ID)
            .setSmallIcon(R.mipmap.ic_launcher)
            .setContentTitle(notificationTitle)
            .setContentText(notificationCurrentLine)
            .setSubText("WCMusic · 锁屏歌词")
            .setStyle(NotificationCompat.BigTextStyle().bigText(lyricText))
            .setContentIntent(pendingIntent)
            .setOngoing(true)
            .setSilent(true)
            .setOnlyAlertOnce(true)
            .setVisibility(NotificationCompat.VISIBILITY_PUBLIC)
            .setCategory(NotificationCompat.CATEGORY_TRANSPORT)
            .setShowWhen(false)
            .build()
    }
}

private data class OverlayStyle(
    val fontFamily: String = "Microsoft YaHei UI",
    val fontSize: Float = 24f,
    val alignment: String = "right",
    val textColor: Int = 0xFFF3F3F3.toInt(),
    val backgroundColor: Int = 0x00000000,
    val opacity: Float = 0f,
    val cornerRadius: Float = 0f,
    val locked: Boolean = true,
)

private class LyricsOverlayView(
    context: Context,
    private var style: OverlayStyle,
) : View(context) {
    private val density = resources.displayMetrics.density
    private val textPaint = Paint(Paint.ANTI_ALIAS_FLAG or Paint.SUBPIXEL_TEXT_FLAG)
    private var lines: List<String> = emptyList()
    private var title = "播放歌曲后将在这里显示歌词"
    private var translation = ""
    private var currentIndex = -1
    private var lineProgress = 0f
    private var displayedIndex = -1f
    private var animationFrom = -1f
    private var animationTo = -1f
    private var animationStart = 0L
    private val animationDuration = 360L

    private var fontKey: String? = null
    private var normalFont = Typeface.DEFAULT
    private var boldFont = Typeface.DEFAULT_BOLD

    init {
        setLayerType(View.LAYER_TYPE_SOFTWARE, null)
        applyStyle(style)
    }

    fun applyStyle(next: OverlayStyle) {
        style = next
        if (fontKey != next.fontFamily) {
            fontKey = next.fontFamily
            normalFont = runCatching {
                if (next.fontFamily.startsWith("/")) Typeface.createFromFile(next.fontFamily)
                else Typeface.create(next.fontFamily, Typeface.NORMAL)
            }.getOrDefault(Typeface.DEFAULT)
            boldFont = Typeface.create(normalFont, Typeface.BOLD)
        }
        textPaint.typeface = normalFont
        background = if (style.opacity <= 0f) {
            null
        } else {
            GradientDrawable().apply {
                setColor(withOpacity(style.backgroundColor, style.opacity))
                cornerRadius = style.cornerRadius * density
            }
        }
        invalidate()
    }

    fun updateLyrics(
        lines: List<String>,
        @Suppress("UNUSED_PARAMETER") currentIndex: Int,
        lineProgress: Float,
        title: String,
        currentLine: String,
        translation: String,
    ) {
        val activeLine = currentLine.trim()
        this.lines = if (activeLine.isNotEmpty()) {
            listOf(activeLine)
        } else {
            lines.take(1)
        }
        this.title = title
        this.translation = translation.trim()
        this.lineProgress = lineProgress.coerceIn(0f, 1f)
        val nextIndex = if (this.lines.isEmpty()) -1 else 0
        if (nextIndex != this.currentIndex) {
            this.currentIndex = nextIndex
            animationFrom = if (displayedIndex < 0f) nextIndex.toFloat() else displayedIndex
            animationTo = nextIndex.toFloat()
            animationStart = System.currentTimeMillis()
        }
        if (nextIndex < 0) displayedIndex = -1f
        postInvalidateOnAnimation()
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        val content = if (lines.isEmpty()) listOf(title.ifBlank { "暂无歌词" }) else lines.take(1)
        val activeIndex = 0
        val baseSize = max(14f, style.fontSize) * density
        val centerY = height * 0.42f
        val baseColor = style.textColor
        val align = Paint.Align.CENTER
        val x = width / 2f
        val horizontalPadding = 16f * density
        val maxWidth = (width - horizontalPadding * 2).coerceAtLeast(1f)
        textPaint.typeface = boldFont
        val primary = fitText(content[activeIndex], maxWidth, baseSize)
        textPaint.textAlign = align
        textPaint.textSize = primary.second
        textPaint.color = Color.rgb(Color.red(baseColor), Color.green(baseColor), Color.blue(baseColor))
        val primaryBaseline = centerY - (textPaint.ascent() + textPaint.descent()) / 2f
        canvas.drawText(primary.first, x, primaryBaseline, textPaint)
        if (currentIndex >= 0) {
            val measured = textPaint.measureText(primary.first).coerceAtLeast(0f)
            val left = x - measured / 2f
            canvas.save()
            canvas.clipRect(left, primaryBaseline + textPaint.descent(), left + measured * lineProgress, primaryBaseline + textPaint.descent() + primary.second)
            textPaint.color = Color.rgb(0, 198, 91)
            canvas.drawText(primary.first, x, primaryBaseline, textPaint)
            canvas.restore()
        }
        if (translation.isNotBlank()) {
            val translationSize = (primary.second * 0.58f).coerceAtLeast(12f * density)
            textPaint.typeface = normalFont
            val translated = fitText(translation, maxWidth, translationSize)
            textPaint.textSize = translated.second
            textPaint.color = Color.argb(190, Color.red(baseColor), Color.green(baseColor), Color.blue(baseColor))
            val translationBaseline = primaryBaseline - textPaint.ascent() + 4f * density
            canvas.drawText(translated.first, x, translationBaseline, textPaint)
        }
    }

    private fun fitText(text: String, maxWidth: Float, baseSize: Float): Pair<String, Float> {
        var size = baseSize
        textPaint.textSize = size
        while (size > 12f * density && textPaint.measureText(text) > maxWidth) {
            size -= density
            textPaint.textSize = size
        }
        if (textPaint.measureText(text) <= maxWidth) return text to size
        val clipped = android.text.TextUtils.ellipsize(
            text,
            android.text.TextPaint(textPaint),
            maxWidth,
            android.text.TextUtils.TruncateAt.END,
        ).toString()
        return clipped to size
    }

    private fun withOpacity(color: Int, opacity: Float): Int = Color.argb(
        (opacity.coerceIn(0f, 1f) * 255).toInt(),
        Color.red(color),
        Color.green(color),
        Color.blue(color),
    )
}
