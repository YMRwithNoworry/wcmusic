import 'dart:convert';
import '../../domain/models/multitrack.dart';
import 'dart:io';

import 'package:path_provider/path_provider.dart';

abstract interface class AudioEffectSettingsStore {
  Future<Multitrack> loadMix();
  Future<void> saveMix(Multitrack mix);
  Future<bool> loadSongSourceFallback();
  Future<void> saveSongSourceFallback(bool enabled);
  Future<bool> loadSpatialAudio();
  Future<void> saveSpatialAudio(bool enabled);
}

class FileAudioEffectSettingsStore implements AudioEffectSettingsStore {
  @override
  Future<Multitrack> loadMix() async {
    if (!_isFlutterTest) {
      try {
        final file = await _settingsFile('multitrack');
        if (await file.exists()) {
          return Multitrack.fromJson(jsonDecode(await file.readAsString()));
        }
      } on Object {
        return const Multitrack();
      }
    }
    return const Multitrack();
  }

  @override
  Future<void> saveMix(Multitrack mix) async {
    if (_isFlutterTest) return;
    final file = await _settingsFile('multitrack');
    await file.parent.create(recursive: true);
    await file.writeAsString(jsonEncode(mix));
  }

  bool get _isFlutterTest => Platform.environment['FLUTTER_TEST'] == 'true';

  @override
  Future<bool> loadSpatialAudio() =>
      _load('audio_effects', 'spatialAudio', false);

  @override
  Future<void> saveSpatialAudio(bool enabled) async {
    try {
      await _save('audio_effects', 'spatialAudio', enabled);
    } on Object {
      // 音效开关仍在当前会话生效，设置文件不可用时保留默认行为。
    }
  }

  @override
  Future<bool> loadSongSourceFallback() =>
      _load('song_source_fallback', 'enabled', true);

  @override
  Future<void> saveSongSourceFallback(bool enabled) =>
      _save('song_source_fallback', 'enabled', enabled);

  Future<bool> _load(String name, String key, bool fallback) async {
    if (_isFlutterTest) return fallback;
    try {
      final file = await _settingsFile(name);
      if (!await file.exists()) return fallback;
      final value = jsonDecode(await file.readAsString());
      return value is Map && value[key] is bool ? value[key] as bool : fallback;
    } on Object {
      return fallback;
    }
  }

  Future<void> _save(String name, String key, bool enabled) async {
    if (_isFlutterTest) return;
    final file = await _settingsFile(name);
    await file.parent.create(recursive: true);
    await file.writeAsString(jsonEncode({key: enabled}));
  }

  Future<File> _settingsFile(String name) async {
    final directory = await getApplicationSupportDirectory();
    return File('${directory.path}${Platform.pathSeparator}$name.json');
  }
}
