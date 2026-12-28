import 'dart:async';

import '../../domain/models/track.dart';
import '../../domain/repositories/source_repository.dart';
import '../services/native_core_bridge.dart';
import '../services/source_script_parser.dart';
import '../services/source_resolver.dart';
import '../services/source_storage.dart';

class MemorySourceRepository implements SourceRepository {
  static const builtInSourceIdPrefix = 'wcmusic-built-in-';
  static const builtInSourceKeys = ['kg', 'kw', 'mg', 'tx', 'wy'];

  MemorySourceRepository({
    this._parser = const SourceScriptParser(),
    NativeCoreBridge? nativeCore,
    this._storage,
    this.builtInScripts = const {},
  }) : _nativeCore = nativeCore ?? NativeCoreBridge();

  final SourceScriptParser _parser;
  final NativeCoreBridge _nativeCore;
  final SourceStorage? _storage;
  final Map<String, String> builtInScripts;
  final List<SourceScript> _sources = [];
  String? _selectedSourceId;
  bool _loaded = false;
  Future<void>? _loading;

  @override
  Future<List<SourceScript>> loadSources() async {
    await _ensureLoaded();
    return List.unmodifiable(_sources);
  }

  @override
  Future<String?> loadSelectedSourceId() async {
    await _ensureLoaded();
    return _selectedSourceId;
  }

  @override
  Future<void> selectSource(String? id) async {
    await _ensureLoaded();
    if (id != null && !_sources.any((source) => source.id == id)) {
      throw StateError('没有找到要选择的音源');
    }
    _selectedSourceId = id;
    await _persist();
  }

  @override
  Future<SourceScript> importScript(String rawScript) async {
    await _ensureLoaded();
    final nativeResult = await _nativeCore.validateSourceAsync(rawScript);
    final data = nativeResult != null && nativeResult['ok'] == true
        ? nativeResult['data']
        : null;
    var source = _parser.parse(
      rawScript,
      manifest: data is Map<String, dynamic> ? data : null,
    );
    if (source.sourceKeys.isEmpty || data == null) {
      source = _parser.parse(
        rawScript,
        manifest: {
          'metadata': {'name': source.name},
          'sources': [
            for (final key in builtInSourceKeys) {'key': key},
          ],
        },
      );
    }
    _sources.add(source);
    await _persist();
    return source;
  }

  @override
  Future<void> deleteSource(String id) async {
    await _ensureLoaded();
    if (id.startsWith(builtInSourceIdPrefix)) {
      throw StateError('内置音源不可删除');
    }
    _sources.removeWhere((source) => source.id == id);
    if (_selectedSourceId == id) _selectedSourceId = null;
    await _persist();
  }

  Future<void> refreshBuiltInSources() async {
    await _ensureLoaded();
    await _updateBuiltInSources(replace: true);
  }

  @override
  Future<String> resolveUrl(
    Track track, {
    String quality = '320k',
    bool background = false,
  }) async {
    await _ensureLoaded();
    final sourceId = track.sourceId;
    if (sourceId == null || sourceId.isEmpty) {
      throw StateError('${track.title} 缺少平台歌曲 ID');
    }
    final sourceKey = track.source.name;
    SourceScript? selected;
    for (final source in _sources) {
      if (source.id == _selectedSourceId) {
        selected = source;
        break;
      }
    }
    if (selected != null) {
      if (!selected.sourceKeys.contains(sourceKey)) {
        throw StateError('所选音源 ${selected.name} 不支持 $sourceKey');
      }
      if (!_supportsQuality(selected, sourceKey, quality)) {
        throw StateError('所选音源 ${selected.name} 不支持 $quality 音质');
      }
      final script = selected.rawScript;
      if (background && _nativeCore.isLoaded) {
        return resolveSourceUrlInBackground(
          script: script,
          source: sourceKey,
          songId: sourceId,
          quality: quality,
        );
      }
      return _nativeCore.resolveSourceUrl(
        script: script,
        source: sourceKey,
        songId: sourceId,
        quality: quality,
      );
    }
    final seen = <String>{};
    final candidates = _sources
        .where(
          (source) =>
              source.sourceKeys.contains(sourceKey) &&
              _supportsQuality(source, sourceKey, quality) &&
              seen.add(source.rawScript.trim()),
        )
        .toList(growable: false);
    if (candidates.isEmpty) throw StateError('没有支持 $sourceKey 的已启用音源');
    return _resolveFromCandidates(
      candidates,
      source: sourceKey,
      songId: sourceId,
      quality: quality,
      background: background,
    );
  }

  bool _supportsQuality(SourceScript source, String sourceKey, String quality) {
    final qualities = source.qualitiesFor(sourceKey);
    return qualities.isEmpty || qualities.contains(quality);
  }

  Future<String> _resolveFromCandidates(
    List<SourceScript> candidates, {
    required String source,
    required String songId,
    required String quality,
    required bool background,
  }) {
    final completer = Completer<String>();
    var remaining = candidates.length;
    Object? lastError;
    for (final candidate in candidates) {
      () async {
        try {
          final url = background && _nativeCore.isLoaded
              ? await resolveSourceUrlInBackground(
                  script: candidate.rawScript,
                  source: source,
                  songId: songId,
                  quality: quality,
                )
              : _nativeCore.resolveSourceUrl(
                  script: candidate.rawScript,
                  source: source,
                  songId: songId,
                  quality: quality,
                );
          if (url.trim().isEmpty) {
            throw StateError('${candidate.name} 没有返回可下载地址');
          }
          if (!completer.isCompleted) completer.complete(url);
        } on Object catch (error) {
          lastError = error;
          remaining -= 1;
          if (remaining == 0 && !completer.isCompleted) {
            completer.completeError(lastError!);
          }
        }
      }();
    }
    return completer.future;
  }

  Future<void> _ensureLoaded() {
    if (_loaded) return Future.value();
    return _loading ??= _load().whenComplete(() => _loading = null);
  }

  Future<void> _load() async {
    final storage = _storage;
    final stored = await storage?.read() ?? const [];
    _selectedSourceId = await storage?.readSelectedSourceId();
    // 旧版本把内置脚本也写进了用户音源库，升级时只恢复用户导入的脚本。
    final imported = stored
        .where(
          (item) =>
              item['isBuiltIn'] != true &&
              !item['id'].toString().startsWith(builtInSourceIdPrefix),
        )
        .toList();
    _sources
      ..clear()
      ..addAll(imported.map(_decode));
    await _updateBuiltInSources(replace: false);
    if (imported.length != stored.length) {
      await _persist();
    }
    _loaded = true;
  }

  Future<void> _updateBuiltInSources({required bool replace}) async {
    final updates = <SourceScript>[];
    final entries = builtInScripts.entries.toList();
    final results = await Future.wait(
      entries.map((entry) => _nativeCore.validateSourceAsync(entry.value)),
    );
    for (final (index, entry) in entries.indexed) {
      final name = entry.key;
      final script = entry.value;
      final nativeResult = results[index];
      final data = nativeResult != null && nativeResult['ok'] == true
          ? nativeResult['data']
          : null;
      final manifest = data is Map<String, dynamic> ? data : null;
      var parsed = _parser.parse(script, manifest: manifest);
      if (parsed.sourceKeys.isEmpty) {
        parsed = _parser.parse(
          script,
          manifest: {
            'metadata': {'name': name},
            'sources': [
              for (final key in builtInSourceKeys) {'key': key},
            ],
          },
        );
      }
      final sourceId = 'wcmusic-built-in-$name';
      updates.add(
        SourceScript(
          id: sourceId,
          name: name,
          version: parsed.version,
          author: parsed.author,
          description: parsed.description,
          sourceKeys: parsed.sourceKeys,
          rawScript: parsed.rawScript,
          qualitiesBySource: parsed.qualitiesBySource,
          isBuiltIn: true,
        ),
      );
    }
    // 等所有脚本准备好后再替换，刷新期间仍可使用已有音源。
    if (replace) {
      _sources.removeWhere(
        (source) => source.id.startsWith(builtInSourceIdPrefix),
      );
    }
    for (final update in updates) {
      _sources.removeWhere((source) => source.id == update.id);
      _sources.add(update);
    }
    // 冷启动时内置脚本在首帧之后才加载，先保留用户选中的内置音源 ID。
    if (!replace &&
        entries.isEmpty &&
        (_selectedSourceId?.startsWith(builtInSourceIdPrefix) ?? false)) {
      return;
    }
    if (_selectedSourceId != null &&
        !_sources.any((source) => source.id == _selectedSourceId)) {
      _selectedSourceId = null;
    }
  }

  Future<void> _persist() async {
    await _storage?.write(
      _sources
          .where((source) => !source.isBuiltIn)
          .map(_encode)
          .toList(growable: false),
      selectedSourceId: _selectedSourceId,
    );
  }

  static Map<String, dynamic> _encode(SourceScript source) => {
    'id': source.id,
    'name': source.name,
    'version': source.version,
    'author': source.author,
    'description': source.description,
    'sourceKeys': source.sourceKeys,
    'rawScript': source.rawScript,
    'isBuiltIn': source.isBuiltIn,
    'qualitiesBySource': source.qualitiesBySource,
  };

  static SourceScript _decode(Map<String, dynamic> value) => SourceScript(
    id: value['id'] as String,
    name: value['name'] as String,
    version: value['version'] as String,
    author: value['author'] as String,
    description: value['description'] as String,
    sourceKeys: (value['sourceKeys'] as List).cast<String>(),
    rawScript: value['rawScript'] as String,
    isBuiltIn: value['isBuiltIn'] as bool? ?? false,
    qualitiesBySource: _decodeQualities(value['qualitiesBySource']),
  );

  static Map<String, List<String>> _decodeQualities(Object? value) {
    if (value is! Map) return const {};
    return {
      for (final entry in value.entries)
        if (entry.key is String && entry.value is List)
          entry.key as String: (entry.value as List).whereType<String>().toList(
            growable: false,
          ),
    };
  }
}
