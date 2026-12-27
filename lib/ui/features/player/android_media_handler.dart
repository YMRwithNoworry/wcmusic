import 'dart:async';

import 'package:audio_service/audio_service.dart';
import 'package:audio_session/audio_session.dart';

import '../../../data/services/diagnostic_log.dart';
import '../../../domain/models/track.dart';
import 'player_view_model.dart';

/// 将现有播放器映射到 Android MediaSession，系统按钮仍使用应用内的队列。
class AndroidMediaHandler extends BaseAudioHandler {
  AndroidMediaHandler(this.model);

  final PlayerViewModel model;
  final _subscriptions = <StreamSubscription<dynamic>>[];
  bool _disposed = false;
  Track? _published;

  Future<void> initialize() async {
    try {
      await AudioService.init(
        builder: () => this,
        config: const AudioServiceConfig(
          androidNotificationChannelId: 'com.wcmusic.app.playback',
          androidNotificationChannelName: '音乐播放',
          androidNotificationIcon: 'drawable/ic_playback',
          artDownscaleWidth: 512,
          artDownscaleHeight: 512,
        ),
      );
      if (_disposed) return;
      _subscriptions.add(
        AudioService.asyncError.listen((error) {
          DiagnosticLog.failure('系统媒体通知', error);
        }),
      );
      model.addListener(sync);
      sync();
      DiagnosticLog.record('系统媒体会话已连接');
      final session = await AudioSession.instance;
      await session.configure(const AudioSessionConfiguration.music());
      if (_disposed) return;
      _subscriptions.addAll([
        playbackState.map((state) => state.playing).distinct().listen((
          playing,
        ) async {
          try {
            final granted = await session.setActive(playing);
            DiagnosticLog.record('媒体会话 playing=$playing focus=$granted');
          } on Object catch (error) {
            DiagnosticLog.failure('音频焦点', error);
          }
        }),
        session.interruptionEventStream.listen((event) {
          if (event.begin && event.type != AudioInterruptionType.duck) {
            unawaited(pause());
          }
        }),
        session.becomingNoisyEventStream.listen((_) => pause()),
      ]);
    } on Object catch (error, stack) {
      DiagnosticLog.failure('初始化系统媒体会话', error, stack);
    }
  }

  void sync() {
    final track = model.current;
    final previous = playbackState.value;
    if (track == null || model.playbackPhase == PlaybackPhase.idle) {
      if (previous.processingState != AudioProcessingState.idle) {
        playbackState.add(PlaybackState());
      }
      if (mediaItem.value != null) mediaItem.add(null);
      return;
    }
    if (model.playbackPhase == PlaybackPhase.loading) {
      // 切歌时保留已启动的前台服务，首次解析成功后才展示播放卡片。
      if (previous.processingState == AudioProcessingState.ready) {
        playbackState.add(
          previous.copyWith(
            processingState: AudioProcessingState.loading,
            updatePosition: Duration.zero,
          ),
        );
      }
      return;
    }
    if (!model.isPlaying &&
        previous.processingState == AudioProcessingState.idle) {
      return;
    }
    final duration = model.playbackDuration;
    final changed = _published != track || mediaItem.value?.duration != duration;
    if (changed) {
      _published = track;
      final artwork = Uri.tryParse(track.artworkUri ?? '');
      mediaItem.add(
        MediaItem(
          id: track.id,
          title: track.title,
          artist: track.artist,
          album: track.album,
          duration: duration,
          artUri: artwork != null && artwork.hasScheme ? artwork : null,
        ),
      );
    }
    // Android 会自行推算进度，仅在状态改变、跳转或播放时钟偏移时校准。
    final drift = (previous.position - model.position).abs();
    if (!changed &&
        previous.processingState == AudioProcessingState.ready &&
        previous.playing == model.isPlaying &&
        (drift == Duration.zero ||
            (model.isPlaying && drift < const Duration(milliseconds: 500)))) {
      return;
    }
    playbackState.add(
      PlaybackState(
        processingState: AudioProcessingState.ready,
        playing: model.isPlaying,
        updatePosition: model.position,
        controls: [
          MediaControl.skipToPrevious,
          model.isPlaying ? MediaControl.pause : MediaControl.play,
          MediaControl.skipToNext,
        ],
        androidCompactActionIndices: const [0, 1, 2],
        systemActions: const {MediaAction.seek},
      ),
    );
  }

  @override
  Future<void> play() async {
    if (model.playbackPhase == PlaybackPhase.ready && !model.isPlaying) {
      await model.togglePlayback();
    }
  }

  @override
  Future<void> pause() async {
    if (model.isPlaying) await model.togglePlayback();
  }

  @override
  Future<void> skipToPrevious() => model.playPrevious();

  @override
  Future<void> skipToNext() => model.playNext();

  @override
  Future<void> seek(Duration position) =>
      model.seek(position.inMilliseconds.toDouble());

  @override
  Future<void> stop() async {
    await pause();
    await super.stop();
    mediaItem.add(null);
  }

  void dispose() {
    _disposed = true;
    model.removeListener(sync);
    for (final subscription in _subscriptions) {
      unawaited(subscription.cancel());
    }
    playbackState.add(PlaybackState());
  }
}
