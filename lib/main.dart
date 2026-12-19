import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:flutter/services.dart';
import 'package:media_kit/media_kit.dart';
import 'package:provider/provider.dart';

import 'app.dart';
import 'data/repositories/file_music_repository.dart';
import 'data/repositories/memory_source_repository.dart';
import 'data/services/source_storage.dart';
import 'data/services/online_search_service.dart';
import 'data/services/desktop_window_service.dart';
import 'ui/features/player/player_view_model.dart';

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  LucideIcons.forceCompileTimeTreeShaking();
  MediaKit.ensureInitialized();
  final windowService = DesktopWindowService();
  await windowService.initialize();
  final builtInSources = <String, String>{};
  for (final asset in [
    'v261219/优质/三音源融合V9.9.9.js',
    'v261219/优质/星海音乐源 v3.2.23.js',
    'v261219/优质/独家音源-v9.js',
  ]) {
    final script = await rootBundle.loadString('assets/sources/$asset');
    final name = asset.split('/').last.replaceFirst(RegExp(r'\.js$'), '');
    builtInSources[name] = script;
  }
  runApp(
    ChangeNotifierProvider(
      create: (_) => PlayerViewModel(
        musicRepository: FileMusicRepository(),
        sourceRepository: MemorySourceRepository(
          storage: FileSourceStorage(),
          builtInScripts: builtInSources,
        ),
        onlineSearchService: MultiSourceOnlineSearchService(),
        windowLifecycleService: windowService,
      )..load(),
      child: const WcMusicApp(),
    ),
  );
}
