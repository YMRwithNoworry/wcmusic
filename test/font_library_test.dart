import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:provider/provider.dart';
import 'package:wcmusic/data/repositories/memory_music_repository.dart';
import 'package:wcmusic/data/repositories/memory_source_repository.dart';
import 'package:wcmusic/data/services/font_catalog.dart';
import 'package:wcmusic/data/services/font_library.dart';
import 'package:wcmusic/ui/features/player/player_view_model.dart';
import 'package:wcmusic/ui/features/settings/font_picker.dart';
import 'test_support.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  test(
    'font import, independent restoration, removal and missing file fallback',
    () async {
      final root = await Directory.systemTemp.createTemp('wc-fonts-');
      addTearDown(() => root.delete(recursive: true));
      FontLibrary open() => FontLibrary(directory: () async => root);
      final lib = open();
      final app = await lib.importFile(
        '设备字体.ttf',
        File('assets/fonts/MiSans-Regular.ttf').openRead(),
      );
      final lyrics = await lib.importFile(
        '歌词.ttf',
        File('assets/fonts/MiSans-Bold.ttf').openRead(),
      );
      final duplicate = await lib.importFile(
        'copy.ttf',
        File(app.path).openRead(),
      );
      expect(duplicate.path, app.path);
      expect((await lib.available()).length, 2);
      await lib.select(FontTarget.app, app);
      await lib.select(FontTarget.lyrics, lyrics);
      await expectLater(lib.remove(app), throwsFormatException);
      final restored = open();
      await restored.restore();
      expect(restored.selected(FontTarget.app)?.family, app.family);
      expect(restored.selected(FontTarget.lyrics)?.family, lyrics.family);
      await restored.select(FontTarget.app, null);
      await restored.remove(app);
      expect(restored.selected(FontTarget.lyrics)?.family, lyrics.family);
      expect(await File(app.path).exists(), false);
      await File(lyrics.path).delete();
      final missing = open();
      await missing.restore();
      expect(missing.selected(FontTarget.app), isNull);
      expect(missing.selected(FontTarget.lyrics), isNull);
    },
  );

  test('invalid font and wrong repository checksum are rejected', () async {
    final lib = FontLibrary();
    await expectLater(
      lib.importFile('broken.ttf', Stream.value([1, 2, 3])),
      throwsFormatException,
    );
    await expectLater(
      lib.importFile(
        'broken.otf',
        File('assets/fonts/MiSans-Regular.ttf').openRead(),
        online: fontCatalog.first,
      ),
      throwsFormatException,
    );
  });

  testWidgets(
    'Android picker previews without applying, applies only to lyrics',
    (tester) async {
      tester.view.physicalSize = const Size(360, 640);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      final model = PlayerViewModel(
        musicRepository: MemoryMusicRepository(),
        sourceRepository: MemorySourceRepository(),
        playerService: FakePlayerService(),
        fontLibrary: _MemoryFonts(),
        onlineSearchService: FakeOnlineSearchService(),
      );
      addTearDown(model.dispose);
      await tester.pumpWidget(
        ChangeNotifierProvider.value(
          value: model,
          child: const MaterialApp(home: Scaffold(body: FontSettings())),
        ),
      );
      await tester.tap(find.text('歌词字体'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('在线字体'));
      await tester.pumpAndSettle();
      expect(find.text('思源黑体'), findsOneWidget);
      expect(find.text('思源宋体'), findsOneWidget);
      await tester.tap(find.text('系统字体'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('DeviceFont'));
      await tester.pumpAndSettle();
      expect(model.lyricsFont, isNull);
      await tester.tap(find.text('应用到歌词和悬浮歌词'));
      await tester.pumpAndSettle();
      expect(model.lyricsFont, 'WCMusic-device');
      expect(model.appFont, isNull);
      expect(tester.takeException(), isNull);
    },
  );
}

class _MemoryFonts extends FontLibrary {
  final choices = <FontTarget, LocalFont?>{};
  @override
  LocalFont? selected(FontTarget target) => choices[target];
  @override
  Future<void> load(LocalFont font) async {}
  @override
  Future<void> select(FontTarget target, LocalFont? font) async {
    choices[target] = font;
  }

  @override
  Future<List<LocalFont>> available({bool system = false}) async => system
      ? const [LocalFont('DeviceFont', '/system/fonts/test.ttf', 'device')]
      : [];
}
