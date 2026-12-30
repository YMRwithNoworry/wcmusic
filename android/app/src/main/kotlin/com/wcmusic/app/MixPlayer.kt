package com.wcmusic.app

import android.content.Context
import android.os.Handler
import android.os.Looper
import androidx.media3.common.MediaItem
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.datasource.DefaultDataSource
import androidx.media3.datasource.DefaultHttpDataSource
import androidx.media3.exoplayer.DefaultRenderersFactory
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.audio.AudioSink
import androidx.media3.exoplayer.audio.DefaultAudioSink
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import io.flutter.embedding.engine.plugins.FlutterPlugin
import io.flutter.plugin.common.MethodChannel

// 跟随 FlutterEngine 生命周期，切到后台或重建 Activity 时继续播放。
class MixPlayer : FlutterPlugin {
    private lateinit var channel: MethodChannel
    private lateinit var context: Context
    private val handler = Handler(Looper.getMainLooper())
    private var player: ExoPlayer? = null
    private val processor = MixProcessor()
    private var generation = 0

    private val tick = object : Runnable {
        override fun run() {
            val p = player ?: return
            send("state", p)
            if (p.isPlaying) handler.postDelayed(this, 100)
        }
    }

    private fun send(kind: String, p: ExoPlayer) {
        channel.invokeMethod(kind, mapOf("id" to generation, "position" to p.currentPosition,
            "duration" to p.duration.coerceAtLeast(0L), "playing" to p.isPlaying))
    }

    private fun stop() {
        handler.removeCallbacks(tick)
        val old = player
        player = null
        old?.release()
    }

    private fun start(uri: String, position: Long, play: Boolean, volume: Float) {
        System.loadLibrary("wcmusic_core")
        val factory = object : DefaultRenderersFactory(context) {
            override fun buildAudioSink(context: Context, enableFloatOutput: Boolean,
                enableAudioTrackPlaybackParams: Boolean): AudioSink =
                DefaultAudioSink.Builder(context).setAudioProcessors(arrayOf(processor)).build()
        }
        val http = DefaultHttpDataSource.Factory().setAllowCrossProtocolRedirects(true)
            .setUserAgent("Mozilla/5.0 (Linux; Android) AppleWebKit/537.36 Chrome/126.0 Mobile Safari/537.36")
        val sources = DefaultMediaSourceFactory(DefaultDataSource.Factory(context, http))
        val p = ExoPlayer.Builder(context, factory).setMediaSourceFactory(sources).build()
        player = p
        p.addListener(object : Player.Listener {
            override fun onEvents(current: Player, events: Player.Events) {
                if (player !== p) return
                handler.removeCallbacks(tick)
                tick.run()
            }
            override fun onPlaybackStateChanged(state: Int) {
                if (player === p && state == Player.STATE_ENDED) send("completed", p)
            }
            override fun onPlayerError(error: PlaybackException) {
                if (player === p) send("failed", p)
            }
        })
        p.volume = volume
        p.setMediaItem(MediaItem.fromUri(uri), position)
        p.playWhenReady = play
        p.prepare()
    }

    override fun onAttachedToEngine(binding: FlutterPlugin.FlutterPluginBinding) {
        context = binding.applicationContext
        channel = MethodChannel(binding.binaryMessenger, "wcmusic/mix")
        channel.setMethodCallHandler { call, result ->
            try {
                when (call.method) {
                    "open" -> {
                        stop()
                        generation = call.argument<Int>("id")!!
                        start(call.argument<String>("uri")!!,
                            call.argument<Number>("position")!!.toLong(),
                            call.argument<Boolean>("play")!!,
                            call.argument<Number>("volume")!!.toFloat())
                    }
                    "settings" -> processor.settings = MixProcessor.Settings(
                        call.argument<Number>("levels")!!.toInt(),
                        call.argument<Number>("pan")!!.toInt(),
                        call.argument<Int>("flags")!!)
                    "toggle" -> player?.let { it.playWhenReady = !it.playWhenReady }
                    "stop" -> stop()
                    "seek" -> player?.seekTo((call.arguments as Number).toLong())
                    "volume" -> player?.volume = (call.arguments as Number).toFloat()
                    else -> return@setMethodCallHandler result.notImplemented()
                }
                result.success(null)
            } catch (e: Exception) {
                result.error("mix", e.message, null)
            } catch (e: UnsatisfiedLinkError) {
                result.error("mix", "多轨音效库不可用", null)
            }
        }
    }

    override fun onDetachedFromEngine(binding: FlutterPlugin.FlutterPluginBinding) {
        channel.setMethodCallHandler(null)
        stop()
    }
}
