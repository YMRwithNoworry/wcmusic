import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:crypto/crypto.dart';
import 'package:flutter/foundation.dart';
import 'package:path/path.dart' as p;
import 'package:path_provider/path_provider.dart';

import 'font_catalog.dart';

enum FontTarget { app, lyrics }

class LocalFont {
  const LocalFont(this.name, this.path, this.id);
  final String name, path, id;
  String get family => 'WCMusic-$id';
}

const _limit = 64 * 1024 * 1024;
const _extensions = {'.ttf', '.otf', '.ttc', '.otc'};

// 只接受带有有效字形和字符映射表的 SFNT 字体。字体集合使用首个字面。
String _inspect(Uint8List bytes) {
  const error = FormatException('无法读取字体，请选择有效的 TTF、OTF 或 TTC 文件');
  if (bytes.length < 12 || bytes.length > _limit) throw error;
  final data = ByteData.sublistView(bytes);
  var offset = 0;
  if (data.getUint32(0) == 0x74746366) {
    if (bytes.length < 16 || data.getUint32(8) == 0) throw error;
    offset = data.getUint32(12);
  }
  if (offset + 12 > bytes.length ||
      !const {
        0x10000,
        0x4f54544f,
        0x74727565,
      }.contains(data.getUint32(offset))) {
    throw error;
  }
  final count = data.getUint16(offset + 4);
  if (offset + 12 + 16 * count > data.lengthInBytes) throw error;
  final tables = <String>{};
  for (var i = 0; i < count; i++) {
    final j = offset + 12 + i * 16;
    final start = data.getUint32(j + 8), length = data.getUint32(j + 12);
    if (start + length > bytes.length) throw error;
    if (length > 0) tables.add(String.fromCharCodes(bytes, j, j + 4));
  }
  if (!tables.containsAll(['cmap', 'head', 'name', 'maxp']) ||
      !tables.any(const {'glyf', 'CFF ', 'CFF2'}.contains)) {
    throw error;
  }
  return sha256.convert(bytes).toString();
}

class FontLibrary {
  FontLibrary({
    this.directory = getApplicationSupportDirectory,
    this.register = ui.loadFontFromList,
  });
  final Future<Directory> Function() directory;
  final Future<void> Function(Uint8List, {String? fontFamily}) register;
  final _loaded = <String>{};
  final _selected = <FontTarget, LocalFont>{};
  LocalFont? selected(FontTarget target) => _selected[target];

  Future<Directory> _root() async =>
      Directory(p.join((await directory()).path, 'fonts'));
  Future<File> _selection(FontTarget target) async =>
      File(p.join((await _root()).path, '${target.name}.json'));

  static const _systemDirs = [
    '/system/fonts',
    '/product/fonts',
    '/system_ext/fonts',
    '/vendor/fonts',
  ];
  Future<List<LocalFont>> available({bool system = false}) async {
    final result = <LocalFont>[];
    for (final path in system ? _systemDirs : [(await _root()).path]) {
      try {
        await for (final file in Directory(path).list(followLinks: false)) {
          if (file is! File ||
              !_extensions.contains(p.extension(file.path).toLowerCase())) {
            continue;
          }
          final name = p.basenameWithoutExtension(file.path);
          if (system) {
            result.add(
              LocalFont(
                name,
                file.path,
                sha256.convert(utf8.encode(file.path)).toString(),
              ),
            );
          } else if (RegExp(r'^[a-f0-9]{64}-.+').hasMatch(name)) {
            result.add(
              LocalFont(name.substring(65), file.path, name.substring(0, 64)),
            );
          }
        }
      } on FileSystemException {
        continue;
      }
    }
    return result..sort((a, b) => a.name.compareTo(b.name));
  }

  Future<void>? _restoring;
  Future<void> restore() => _restoring ??= _restore();
  Future<void> _restore() async {
    for (final target in FontTarget.values) {
      try {
        final file = await _selection(target);
        if (!await file.exists()) continue;
        final path = jsonDecode(await file.readAsString());
        if (path is! String) {
          _selected.remove(target);
          continue;
        }
        final fonts = await available(
          system: _systemDirs.contains(p.dirname(path)),
        );
        final font = fonts.firstWhere((e) => e.path == path);
        await load(font);
        _selected[target] = font;
      } on Object {
        _selected.remove(target);
      }
    }
  }

  Future<void> load(LocalFont font) async {
    if (_loaded.contains(font.id)) return;
    final file = File(font.path);
    if (await file.length() > _limit) {
      throw const FormatException('单个字体不能超过 64 MB');
    }
    final bytes = await file.readAsBytes();
    final hash = await compute(_inspect, bytes);
    if (!_systemDirs.contains(p.dirname(font.path)) && hash != font.id) {
      throw const FormatException('字体文件已损坏，请重新导入');
    }
    await register(bytes, fontFamily: font.family);
    _loaded.add(font.id);
  }

  Future<void> select(FontTarget target, LocalFont? font) async {
    await _restoring;
    if (font != null) await load(font);
    final file = await _selection(target);
    await file.parent.create(recursive: true);
    final tmp = File('${file.path}.tmp');
    await tmp.writeAsString(jsonEncode(font?.path), flush: true);
    await tmp.rename(file.path);
    if (font == null) {
      _selected.remove(target);
    } else {
      _selected[target] = font;
    }
  }

  Future<void> remove(LocalFont font) async {
    await _restoring;
    if (_selected.values.any((f) => f.path == font.path)) {
      throw const FormatException('请先切换正在使用的字体');
    }
    if (p.dirname(font.path) != (await _root()).path) {
      throw const FormatException('无法删除系统字体');
    }
    await File(font.path).delete();
  }

  Future<LocalFont> importFile(
    String name,
    Stream<List<int>> stream, {
    OnlineFont? online,
    ValueChanged<double>? progress,
  }) async {
    final ext = p.extension(name).toLowerCase();
    if (!_extensions.contains(ext)) {
      throw const FormatException('请选择 TTF、OTF 或 TTC 字体文件');
    }
    final buffer = BytesBuilder(copy: false);
    await for (final part in stream) {
      if (buffer.length + part.length > (online?.size ?? _limit)) {
        throw const FormatException('字体大小超出限制');
      }
      buffer.add(part);
      if (online != null) progress?.call(buffer.length / online.size);
    }
    final bytes = buffer.takeBytes();
    final hash = await compute(_inspect, bytes);
    if (online != null &&
        (hash != online.hash || bytes.length != online.size)) {
      throw const FormatException('字体下载不完整或校验失败，请重试');
    }
    for (final font in await available()) {
      if (font.id == hash && await File(font.path).length() == bytes.length) {
        if (await compute(_inspect, await File(font.path).readAsBytes()) ==
            hash) {
          return font;
        }
      }
    }
    final label =
        online?.name ??
        String.fromCharCodes(
          p
              .basenameWithoutExtension(name)
              .replaceAll(RegExp(r'[\x00-\x1f/\\]'), '_')
              .runes
              .take(42),
        );
    final root = await _root();
    await root.create(recursive: true);
    final file = File(p.join(root.path, '$hash-$label$ext'));
    final tmp = File('${file.path}.tmp');
    try {
      await tmp.writeAsBytes(bytes, flush: true);
      await tmp.rename(file.path);
    } finally {
      if (await tmp.exists()) await tmp.delete();
    }
    return LocalFont(label, file.path, hash);
  }

  Future<LocalFont> download(
    OnlineFont font,
    ValueChanged<double> progress,
  ) async {
    try {
      return await _fetch(font, font.url, progress);
    } on IOException {
      // 直连仓库不可用时，仍使用同一提交和校验值。
    } on TimeoutException {
      // 改用镜像重试一次。
    }
    progress(0);
    final parts = font.path.split('/');
    final mirror = Uri.https(
      'cdn.jsdelivr.net',
      '/gh/${parts[0]}/${parts[1]}@${parts[2]}/${parts.skip(3).join("/")}',
    );
    return _fetch(font, mirror, progress);
  }

  Future<LocalFont> _fetch(
    OnlineFont font,
    Uri url,
    ValueChanged<double> progress,
  ) async {
    final client = HttpClient()
      ..connectionTimeout = const Duration(seconds: 15);
    try {
      final request = await client.getUrl(url);
      final response = await request.close().timeout(
        const Duration(seconds: 20),
      );
      if (response.statusCode != 200) throw const HttpException('字体仓库暂时不可用');
      return await importFile(
        p.basename(font.path),
        response.timeout(const Duration(seconds: 20)),
        online: font,
        progress: progress,
      );
    } finally {
      client.close(force: true);
    }
  }
}
