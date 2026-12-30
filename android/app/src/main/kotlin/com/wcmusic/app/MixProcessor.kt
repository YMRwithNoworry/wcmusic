package com.wcmusic.app

import androidx.annotation.Keep
import androidx.media3.common.C
import androidx.media3.common.audio.AudioProcessor.AudioFormat
import androidx.media3.common.audio.BaseAudioProcessor
import java.nio.ByteBuffer
import java.nio.ByteOrder

@Keep
class MixProcessor : BaseAudioProcessor() {
    data class Settings(val levels: Int, val pan: Int, val flags: Int)
    @Volatile var settings = Settings(0, 0, 0)

    private external fun create(rate: Int): Long
    private external fun destroy(handle: Long)
    private external fun process(handle: Long, pcm: ByteBuffer, levels: Int, pan: Int, flags: Int)
    private var handle = 0L
    private val block = ByteBuffer.allocateDirect(4096).order(ByteOrder.nativeOrder())
    private var pending = 0

    override fun onConfigure(input: AudioFormat): AudioFormat {
        if (input.encoding != C.ENCODING_PCM_16BIT || input.channelCount !in 1..2) {
            throw androidx.media3.common.audio.AudioProcessor.UnhandledAudioFormatException(input)
        }
        return AudioFormat(input.sampleRate, 2, input.encoding)
    }

    override fun onFlush() {
        if (handle != 0L) destroy(handle)
        handle = 0L
        block.clear()
        pending = 0
    }

    private fun step(out: ByteBuffer) {
        val valid = block.position()
        while (block.hasRemaining()) block.putShort(0)
        val s = settings
        process(handle, block, s.levels, s.pan, s.flags)
        block.clear()
        block.limit(pending)
        out.put(block)
        block.clear()
        pending = valid
    }

    override fun queueInput(input: ByteBuffer) {
        if (handle == 0L) handle = create(inputAudioFormat.sampleRate)
        val mono = inputAudioFormat.channelCount == 1
        val bytes = input.remaining() * (if (mono) 2 else 1)
        val out = replaceOutputBuffer(bytes + block.capacity())
        while (input.hasRemaining()) {
            val left = input.short
            block.putShort(left)
            block.putShort(if (mono) left else input.short)
            if (!block.hasRemaining()) step(out)
        }
        out.flip()
    }

    override fun onQueueEndOfStream() {
        val out = replaceOutputBuffer(pending + block.position())
        if (block.position() > 0) step(out)
        if (pending > 0) step(out)
        out.flip()
    }
}
