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
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min

class LyricsOverlayService : Service() {
    companion object {
        const val ACTION_SHOW = "com.wcmusic.app.lyrics.SHOW"
        const val ACTION_UPDATE = "com.wcmusic.app.lyrics.UPDATE"
        const val ACTION_STYLE = "com.wcmusic.app.lyrics.STYLE"
        const val ACTION_HIDE = "com.wcmusic.app.lyrics.HIDE"
        const val EXTRA_TITLE = "title"
        const val EXTRA_CURRENT_LINE = "currentLine"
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
                notificationNextLine = intent.getStringExtra(EXTRA_NEXT_LINE).orEmpty()
                startForegroundIfNeeded()
                updateLockScreenNotification()
                showOverlay()
                val lines = intent.getStringArrayListExtra(EXTRA_LINES).orEmpty()
                val fallback = intent.getStringExtra(EXTRA_CURRENT_LINE).orEmpty()
                overlayView?.updateLyrics(
                    lines = if (lines.isEmpty() && fallback.isNotBlank()) listOf(fallback) else lines,
                    currentIndex = intent.getIntExtra(EXTRA_CURRENT_INDEX, -1),
                    lineProgress = intent.getDoubleExtra(EXTRA_LINE_PROGRESS, 0.0).toFloat(),
                    title = intent.getStringExtra(EXTRA_TITLE).orEmpty(),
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
                overlayView?.let { windowManager.updateViewLayout(it, params) }
            }
        }
    }

    @SuppressLint("ClickableViewAccessibility")
    private fun showOverlay() {
        if (overlayView != null) {
            overlayView?.applyStyle(style)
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
            (resources.displayMetrics.widthPixels * 0.94f).toInt(),
            (density * 278).toInt(),
            type,
            WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or
                WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN,
            android.graphics.PixelFormat.TRANSLUCENT,
        ).apply {
            gravity = Gravity.TOP or Gravity.START
            val saved = pendingPosition
            x = saved?.first?.toInt() ?: (resources.displayMetrics.widthPixels * 0.03f).toInt()
            y = saved?.second?.toInt() ?: (resources.displayMetrics.heightPixels * 0.68f).toInt()
        }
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
        val lyricText = if (notificationNextLine.isBlank()) {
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
    val backgroundColor: Int = 0xFF141416.toInt(),
    val opacity: Float = 0.92f,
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
    private var currentIndex = -1
    private var lineProgress = 0f
    private var displayedIndex = -1f
    private var animationFrom = -1f
    private var animationTo = -1f
    private var animationStart = 0L
    private val animationDuration = 360L

    init {
        setLayerType(View.LAYER_TYPE_SOFTWARE, null)
        applyStyle(style)
    }

    fun applyStyle(next: OverlayStyle) {
        style = next
        textPaint.typeface = Typeface.create(style.fontFamily, Typeface.NORMAL)
        background = GradientDrawable().apply {
            setColor(withOpacity(style.backgroundColor, style.opacity))
            cornerRadius = style.cornerRadius * density
        }
        invalidate()
    }

    fun updateLyrics(lines: List<String>, currentIndex: Int, lineProgress: Float, title: String) {
        this.lines = lines
        this.title = title
        this.lineProgress = lineProgress.coerceIn(0f, 1f)
        val nextIndex = if (lines.isEmpty()) -1 else currentIndex.coerceIn(0, lines.lastIndex)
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
        val content = if (lines.isEmpty()) listOf(title.ifBlank { "暂无歌词" }) else lines
        val activeIndex = if (currentIndex >= 0) currentIndex else 0
        val animatedIndex = if (animationStart == 0L || animationFrom == animationTo) {
            activeIndex.toFloat()
        } else {
            val elapsed = (System.currentTimeMillis() - animationStart).coerceAtLeast(0L)
            val progress = (elapsed.toFloat() / animationDuration).coerceIn(0f, 1f)
            val eased = 1f - (1f - progress) * (1f - progress) * (1f - progress)
            displayedIndex = animationFrom + (animationTo - animationFrom) * eased
            if (progress < 1f) postInvalidateOnAnimation() else displayedIndex = animationTo
            displayedIndex
        }
        val baseSize = max(16f, style.fontSize) * density
        val spacing = baseSize * 1.65f
        val centerY = height * 0.5f
        val baseColor = style.textColor
        val align = when (style.alignment) {
            "left" -> Paint.Align.LEFT
            "center" -> Paint.Align.CENTER
            else -> Paint.Align.RIGHT
        }
        textPaint.textAlign = align
        textPaint.textSize = baseSize

        for (index in content.indices) {
            val offset = index - animatedIndex
            if (abs(offset) > 3.5f) continue
            val y = centerY + offset * spacing
            val distance = abs(offset)
            val alpha = (255f * (1f - min(distance / 4f, 0.72f))).toInt().coerceIn(70, 255)
            textPaint.color = Color.argb(alpha, Color.red(baseColor), Color.green(baseColor), Color.blue(baseColor))
            textPaint.typeface = Typeface.create(style.fontFamily, if (distance < 0.5f) Typeface.BOLD else Typeface.NORMAL)
            val x = when (align) {
                Paint.Align.LEFT -> 22f * density
                Paint.Align.CENTER -> width / 2f
                Paint.Align.RIGHT -> width - 22f * density
            }
            val baseline = y - (textPaint.ascent() + textPaint.descent()) / 2f
            canvas.drawText(content[index], x, baseline, textPaint)
            if (index == activeIndex && currentIndex >= 0) {
                val measured = textPaint.measureText(content[index]).coerceAtLeast(0f)
                val left = when (align) {
                    Paint.Align.LEFT -> x
                    Paint.Align.CENTER -> x - measured / 2f
                    Paint.Align.RIGHT -> x - measured
                }
                canvas.save()
                canvas.clipRect(left, y - spacing / 2f, left + measured * lineProgress, y + spacing / 2f)
                textPaint.color = Color.rgb(0, 198, 91)
                canvas.drawText(content[index], x, baseline, textPaint)
                canvas.restore()
            }
        }
    }

    private fun withOpacity(color: Int, opacity: Float): Int = Color.argb(
        (opacity.coerceIn(0f, 1f) * 255).toInt(),
        Color.red(color),
        Color.green(color),
        Color.blue(color),
    )
}
