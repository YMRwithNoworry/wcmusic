import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:provider/provider.dart';
import 'package:wcmusic/data/repositories/memory_music_repository.dart';
import 'package:wcmusic/data/repositories/memory_source_repository.dart';
import 'package:wcmusic/domain/models/multitrack.dart';
import 'package:wcmusic/ui/features/player/player_view_model.dart';
import 'package:wcmusic/ui/features/player/playback_controls.dart';

import 'test_support.dart';

void main() {
  test('four independent gains, signed pan, mute, solo and spatial flags', () {
    var mix = const Multitrack();
    for (var i = 0; i < 4; i++) {
      mix = mix.adjust(i, level: 150 - i, position: i.isEven ? 100 : -100);
    }
    mix = mix.adjust(1, toggleMute: true).adjust(3, toggleSolo: true);
    expect(mix.nativeSettings(true), {
      'levels': 0x93949596.toSigned(32),
      'pan': 0x9c649c64.toSigned(32),
      'flags': 389,
    });
    expect(
      Multitrack.fromJson(mix.toJson()).nativeSettings(true),
      mix.nativeSettings(true),
    );
    expect(mix.toggle(false).enabled, isFalse);
    expect(mix.adjust(3, toggleSolo: true).solo, -1);
    expect(
      Multitrack.fromJson({
        'levels': [200, null, -1],
        'solo': 5,
      }).levels,
      [150, 100, 0, 100],
    );
  });

  testWidgets('Android mixer adjusts playback and saves on dismiss', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(360, 680);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final player = FakePlayerService();
    final store = FakeAudioEffectSettingsStore()
      ..mix = Multitrack.presets['舞台感']!;
    final model = PlayerViewModel(
      musicRepository: MemoryMusicRepository(),
      sourceRepository: MemorySourceRepository(),
      playerService: player,
      audioEffectSettingsStore: store,
      onlineSearchService: FakeOnlineSearchService(),
    );
    addTearDown(model.dispose);
    await model.load();
    expect(player.mix.pan, [0, -28, 0, 32]);
    await tester.pumpWidget(
      ChangeNotifierProvider.value(
        value: model,
        child: MaterialApp(
          theme: ThemeData(platform: TargetPlatform.android),
          home: const Scaffold(
            body: VolumeControl(showLabel: false, showMixer: true),
          ),
        ),
      ),
    );
    await tester.tap(find.byTooltip('多轨音效'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('人声突出'));
    await tester.pumpAndSettle();
    expect(player.mix.levels, [120, 80, 85, 75]);
    await tester.tap(find.text('独听').first);
    await tester.pumpAndSettle();
    expect(player.mix.solo, 0);
    await tester.tap(find.text('静音').first);
    await tester.pumpAndSettle();
    expect(player.mix.muted(0), true);
    await tester.scrollUntilVisible(
      find.text('其他伴奏'),
      100,
      scrollable: find.byType(Scrollable).last,
    );
    await tester.tap(find.text('完成'));
    await tester.pumpAndSettle();
    expect(store.mix.muted(0), true);
    expect(tester.takeException(), isNull);
  });
}
