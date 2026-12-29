import 'dart:convert';
import 'dart:ffi';
import 'dart:isolate';
import 'package:ffi/ffi.dart';
import 'package:flutter/services.dart';
import 'package:path_provider/path_provider.dart';
import '../../domain/models/track.dart';

typedef Json = Map<String, dynamic>;

class DavService {
  static const vault = MethodChannel('wcmusic/dav');
  static Future<dynamic> call(
    String op, {
    String id = '',
    String path = '',
    Json? mount,
    String? password,
  }) async {
    final folder = (await getApplicationSupportDirectory()).path;
    final key = {'id': id};
    if (['scan', 'play', 'list'].contains(op)) {
      password = await vault.invokeMethod<String>('read', key);
    }
    final request = jsonEncode({
      'op': op,
      'id': id,
      'path': path,
      'folder': '$folder/dav',
      'mount': mount,
      'password': password,
    });
    if (op == 'save' || op == 'delete') {
      final previous = await vault.invokeMethod<String>('read', key);
      await vault.invokeMethod<void>(op, {...key, 'password': password});
      try {
        return await Isolate.run(() => _native(request));
      } catch (_) {
        await vault.invokeMethod<void>('save', {
          ...key,
          'password': previous ?? '',
        });
        rethrow;
      }
    }
    return Isolate.run(() => _native(request));
  }

  static dynamic _native(String request) {
    final lib = DynamicLibrary.open('libwcmusic_core.so');
    final run = lib
        .lookupFunction<
          Pointer<Utf8> Function(Pointer<Utf8>),
          Pointer<Utf8> Function(Pointer<Utf8>)
        >('wcmusic_dav');
    final free = lib
        .lookupFunction<
          Void Function(Pointer<Utf8>),
          void Function(Pointer<Utf8>)
        >('wcmusic_string_free');
    final input = request.toNativeUtf8();
    final output = run(input);
    try {
      final result = jsonDecode(output.toDartString());
      if (result['error'] != null) throw Exception(result['error']);
      return result['data'];
    } finally {
      malloc.free(input);
      free(output);
    }
  }

  static Track track(Json t) => Track(
    id: t['id'],
    title: t['title'],
    artist: t['artist'],
    album: t['album'],
    duration: Duration(milliseconds: t['durationMs']),
    uri: t['uri'],
    artworkUri: t['artworkUri'],
    source: TrackSource.webDav,
    sourceId: t['sourceId'],
  );
}
