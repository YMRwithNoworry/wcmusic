import 'dart:async';
import 'dart:io';

import 'package:media_kit/media_kit.dart' hide Track;

import '../../domain/models/track.dart';

abstract interface class AudioPlayerService {
  Stream<bool> get playing;
  Stream<Duration> get position;
  Stream<Duration> get duration;
  Stream<double> get volume;
  Stream<void> get completed;
  Stream<String> get errors;
  Future<void> play(Track track);
  Future<void> toggle();
  Future<void> stop();
  Future<void> seek(Duration position);
  Future<void> setVolume(double volume);
  Future<void> setSpatialAudioEnabled(bool enabled);
  Future<void> dispose();
}

/// 让应用可以先绘制界面，再创建 MediaKit 的原生播放器。
/// Android 冷启动时创建 Player 可能阻塞首帧，延迟服务会在引擎准备好后接管播放。
class DeferredAudioPlayerService implements AudioPlayerService {
  PlayerService? _delegate;
  final _playingController = StreamController<bool>.broadcast();
  final _positionController = StreamController<Duration>.broadcast();
  final _durationController = StreamController<Duration>.broadcast();
  final _volumeController = StreamController<double>.broadcast();
  final _completedController = StreamController<void>.broadcast();
  final _errorController = StreamController<String>.broadcast();
  final List<StreamSubscription<dynamic>> _subscriptions = [];
  double? _pendingVolume;

  Future<void> initialize() async {
    if (_delegate != null) return;
    final delegate = PlayerService();
    _delegate = delegate;
    _subscriptions.addAll([
      delegate.playing.listen(_playingController.add),
      delegate.position.listen(_positionController.add),
      delegate.duration.listen(_durationController.add),
      delegate.volume.listen(_volumeController.add),
      delegate.completed.listen((_) => _completedController.add(null)),
      delegate.errors.listen(_errorController.add),
    ]);
    final volume = _pendingVolume;
    if (volume != null) await delegate.setVolume(volume);
  }

  @override
  Stream<bool> get playing => _playingController.stream;

  @override
  Stream<Duration> get position => _positionController.stream;

  @override
  Stream<Duration> get duration => _durationController.stream;

  @override
  Stream<double> get volume => _volumeController.stream;

  @override
  Stream<void> get completed => _completedController.stream;

  @override
  Stream<String> get errors => _errorController.stream;

  @override
  Future<void> play(Track track) => _delegate?.play(track) ?? Future.value();

  @override
  Future<void> toggle() => _delegate?.toggle() ?? Future.value();

  @override
  Future<void> stop() => _delegate?.stop() ?? Future.value();

  @override
  Future<void> seek(Duration position) =>
      _delegate?.seek(position) ?? Future.value();

  @override
  Future<void> setVolume(double volume) async {
    _pendingVolume = volume;
    await _delegate?.setVolume(volume);
  }

  @override
  Future<void> setSpatialAudioEnabled(bool enabled) async {
    await _delegate?.setSpatialAudioEnabled(enabled);
  }

  @override
  Future<void> dispose() async {
    for (final subscription in _subscriptions) {
      await subscription.cancel();
    }
    await _delegate?.dispose();
    await _playingController.close();
    await _positionController.close();
    await _durationController.close();
    await _volumeController.close();
    await _completedController.close();
    await _errorController.close();
  }
}

class PlayerService implements AudioPlayerService {
  PlayerService() : player = Player() {
    _errorSubscription = player.stream.error.listen((_) {
      final track = _networkTrack;
      if (track != null && !_retriedWithoutProxy) {
        _retriedWithoutProxy = true;
        unawaited(_retryWithoutProxy(track));
      }
    });
  }

  final Player player;
  late final StreamSubscription<String> _errorSubscription;
  Track? _networkTrack;
  bool _retriedWithoutProxy = false;

  @override
  Stream<bool> get playing => player.stream.playing;

  @override
  Stream<Duration> get position => player.stream.position;

  @override
  Stream<Duration> get duration => player.stream.duration;

  @override
  Stream<double> get volume => player.stream.volume.map(
    (value) => (value / 100).clamp(0.0, 1.0).toDouble(),
  );

  @override
  Stream<void> get completed => player.stream.completed;

  @override
  Stream<String> get errors => player.stream.error;

  @override
  Future<void> play(Track track) async {
    if (track.uri.isEmpty) return;
    final resource = _playableResource(track.uri);
    if (!_isNetworkTrack(track) && track.source == TrackSource.local) {
      await _validateLocalFile(resource);
    }
    _networkTrack = _isNetworkTrack(track) ? track : null;
    _retriedWithoutProxy = false;
    if (_isNetworkTrack(track)) await _configureNetworkPlayback();
    await player.open(
      Media(
        resource,
        httpHeaders: const {
          'User-Agent':
              'Mozilla/5.0 (Windows NT 10.0; Win64; x64) '
              'AppleWebKit/537.36 Chrome/126.0 Safari/537.36',
        },
      ),
      play: true,
    );
  }

  @override
  Future<void> toggle() => player.playOrPause();

  @override
  Future<void> stop() => player.stop();

  @override
  Future<void> seek(Duration position) => player.seek(position);

  @override
  Future<void> setVolume(double volume) =>
      player.setVolume(volume.clamp(0.0, 1.0) * 100);

  @override
  Future<void> setSpatialAudioEnabled(bool enabled) async {
    final platform = player.platform;
    if (platform is! NativePlayer) return;
    await platform.future;
    await platform.setProperty(
      'af',
      enabled ? 'lavfi=[extrastereo=m=2.0:c=0]' : '',
    );
  }

  Future<void> _retryWithoutProxy(Track track) async {
    final platform = player.platform;
    if (platform is! NativePlayer) return;
    await platform.setProperty('http-proxy', '');
    if (_networkTrack?.id != track.id) return;
    await player.open(
      Media(
        track.uri,
        httpHeaders: const {
          'User-Agent':
              'Mozilla/5.0 (Windows NT 10.0; Win64; x64) '
              'AppleWebKit/537.36 Chrome/126.0 Safari/537.36',
        },
      ),
      play: true,
    );
  }

  Future<void> _configureNetworkPlayback() async {
    final platform = player.platform;
    if (platform is! NativePlayer) return;
    await platform.future;
    await platform.setProperty('http-proxy', '');
    // mpv 的 network-timeout 单位是秒。15000 会让无响应的音源看起来像
    // 播放器卡死数小时，Windows 端应在有限时间内交给上层回退处理。
    await platform.setProperty('network-timeout', '15');
    await platform.setProperty('user-agent', 'Mozilla/5.0');
  }

  bool _isNetworkTrack(Track track) {
    final scheme = Uri.tryParse(track.uri)?.scheme.toLowerCase();
    return scheme == 'http' || scheme == 'https';
  }

  String _playableResource(String value) {
    final uri = Uri.tryParse(value);
    if (uri?.scheme.toLowerCase() != 'file') return value;
    try {
      return File.fromUri(uri!).path;
    } on Object catch (error) {
      throw StateError('本地音频路径无效：$error');
    }
  }

  Future<void> _validateLocalFile(String resource) async {
    final file = File(resource);
    try {
      final stat = await file.stat();
      if (stat.type != FileSystemEntityType.file) {
        throw StateError('本地音频文件不存在');
      }
      if (stat.size == 0) {
        throw StateError('本地音频文件为空');
      }
    } on FileSystemException catch (error) {
      throw StateError('无法读取本地音频文件：${error.message}');
    }
  }

  @override
  Future<void> dispose() async {
    await _errorSubscription.cancel();
    await player.dispose();
  }
}
