import 'dart:convert';
import 'dart:io';
import 'package:path_provider/path_provider.dart';

class AmllSettings {
  const AmllSettings({
    this.flow = true,
    this.motion = true,
    this.blur = true,
    this.quality = 0,
    this.speed = 1,
  });
  final bool flow, motion, blur;
  final int quality;
  final double speed;
  AmllSettings copy({
    bool? flow,
    bool? motion,
    bool? blur,
    int? quality,
    double? speed,
  }) => AmllSettings(
    flow: flow ?? this.flow,
    motion: motion ?? this.motion,
    blur: blur ?? this.blur,
    quality: quality ?? this.quality,
    speed: speed ?? this.speed,
  );
  static Future<File> file() async =>
      File('${(await getApplicationSupportDirectory()).path}/amll.json');
  static Future<AmllSettings> load() async {
    try {
      final m = jsonDecode(await (await file()).readAsString());
      return AmllSettings(
        flow: m['flow'],
        motion: m['motion'],
        blur: m['blur'],
        quality: (m['quality'] as int).clamp(0, 3),
        speed: (m['speed'] as num).toDouble().clamp(.25, 2),
      );
    } catch (_) {
      return const AmllSettings();
    }
  }

  Future<void> save() async {
    await (await file()).writeAsString(
      jsonEncode({
        'flow': flow,
        'motion': motion,
        'blur': blur,
        'quality': quality,
        'speed': speed,
      }),
    );
  }
}
