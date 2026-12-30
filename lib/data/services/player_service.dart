import 'dart:async';
import 'dart:io';
import 'package:flutter/services.dart';
import '../../domain/models/multitrack.dart';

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

const mixUnavailable = '此音源不支持多轨音效，已切回普通播放';

abstract interface class MultitrackPlayer {
  Future<void> setMultitrack(Multitrack value);
}

/// 让应用可以先绘制界面，再创建 MediaKit 的原生播放器。
/// Android 冷启动时创建 Player 可能阻塞首帧，延迟服务会在引擎准备好后接管播放。
class DeferredAudioPlayerService
    implements AudioPlayerService, MultitrackPlayer {
  static const _channel = MethodChannel('wcmusic/mix');
  Multitrack _mix = const Multitrack();
  bool _unsupported = false;
  bool _native = false, _spatial = false, _resume = false;
  Track? _track;
  int _generation = 0;
  Future<void> _queue = Future.value();

  Future<void> _serialize(Future<void> Function() work) {
    final result = _queue.then((_) => work());
    _queue = result.catchError((Object _) {});
    return result;
  }

  Future<void> _event(MethodCall event) async {
    final data = event.arguments as Map;
    if (!_native || data['id'] != _generation) return;
    final pos = Duration(milliseconds: data['position'] as int);
    if (event.method == 'failed') {
      final id = _generation;
      try {
        await _serialize(() async {
          if (!_native || id != _generation) return;
          await _fallback(pos);
        });
      } catch (e) {
        _errorController.add(e.toString());
      }
    } else if (event.method == 'completed') {
      _completedController.add(null);
    } else {
      _playingController.add(data['playing'] as bool);
      _positionController.add(pos);
      _durationController.add(Duration(milliseconds: data['duration'] as int));
    }
  }

  Future<void> _fallback(Duration position) async {
    _unsupported = true;
    _native = false;
    await _channel.invokeMethod<void>('stop');
    final delegate = _delegate!;
    await delegate.setVolume(_pendingVolume ?? 1);
    await delegate.play(_track!);
    if (position > Duration.zero) await delegate.seek(position);
    if (!_resume) await delegate.player.pause();
    _errorController.add(mixUnavailable);
  }

  Future<void> _openNative(Duration position, bool resume) async {
    _native = true;
    _resume = resume;
    try {
      await _delegate!.stop();
      await _applyMix();
      await _channel.invokeMethod<void>('open', {
        'id': ++_generation,
        'uri': _track!.uri,
        'position': position.inMilliseconds,
        'volume': _pendingVolume ?? 1.0,
        'play': resume,
      });
    } catch (_) {
      await _fallback(position);
    }
  }

  Future<void> _applyMix() =>
      _channel.invokeMethod<void>('settings', _mix.nativeSettings(_spatial));

  @override
  Future<void> setMultitrack(Multitrack value) => _serialize(() async {
    _mix = value;
    if (!Platform.isAndroid || _delegate == null) return;
    if (_native) {
      await _applyMix();
    } else if (!_unsupported && (value.enabled || _spatial) && _track != null) {
      final state = _delegate!.player.state;
      await _openNative(state.position, state.playing);
    }
  });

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
    if (Platform.isAndroid) _channel.setMethodCallHandler(_event);
    if (_spatial && !Platform.isAndroid) {
      await delegate.setSpatialAudioEnabled(true);
    }
    _subscriptions.addAll([
      delegate.playing.where((_) => !_native).listen(_playingController.add),
      delegate.position.where((_) => !_native).listen(_positionController.add),
      delegate.duration.where((_) => !_native).listen(_durationController.add),
      delegate.volume.where((_) => !_native).listen(_volumeController.add),
      delegate.completed
          .where((_) => !_native)
          .listen((_) => _completedController.add(null)),
      delegate.errors.where((_) => !_native).listen(_errorController.add),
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
  Future<void> play(Track track) => _serialize(() async {
    _unsupported = false;
    _track = track;
    if (Platform.isAndroid && (_mix.enabled || _spatial) && _delegate != null) {
      await _openNative(Duration.zero, true);
    } else {
      if (_native) await _channel.invokeMethod<void>('stop');
      _native = false;
      await _delegate?.play(track);
    }
  });

  @override
  Future<void> toggle() => _serialize(() async {
    if (_native) {
      _resume = !_resume;
      await _channel.invokeMethod<void>('toggle');
    } else {
      await _delegate?.toggle();
    }
  });

  @override
  Future<void> stop() => _serialize(() async {
    _track = null;
    if (_native) {
      _native = false;
      await _channel.invokeMethod<void>('stop');
      _playingController.add(false);
      _positionController.add(Duration.zero);
    } else {
      await _delegate?.stop();
    }
  });

  @override
  Future<void> seek(Duration position) => _serialize(() async {
    if (_native) {
      await _channel.invokeMethod<void>('seek', position.inMilliseconds);
    } else {
      await _delegate?.seek(position);
    }
  });

  @override
  Future<void> setVolume(double volume) async {
    _pendingVolume = volume;
    if (_native) {
      await _channel.invokeMethod<void>('volume', volume);
      _volumeController.add(volume);
    }
    await _delegate?.setVolume(volume);
  }

  @override
  Future<void> setSpatialAudioEnabled(bool enabled) async {
    _spatial = enabled;
    if (Platform.isAndroid) {
      await setMultitrack(_mix);
    } else {
      await _delegate?.setSpatialAudioEnabled(enabled);
    }
  }

  @override
  Future<void> dispose() async {
    await _queue;
    if (Platform.isAndroid) {
      _channel.setMethodCallHandler(null);
      if (_native) await _channel.invokeMethod<void>('stop');
    }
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
  Future<void> stop() {
    _networkTrack = null;
    return player.stop();
  }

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
