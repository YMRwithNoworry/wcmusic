import 'dart:async';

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
  final windowService = DesktopWindowService();
  await windowService.initialize();
  runApp(_Startup(windowService: windowService));
}

class _Startup extends StatefulWidget {
  const _Startup({required this.windowService});

  final DesktopWindowService windowService;

  @override
  State<_Startup> createState() => _StartupState();
}

class _StartupState extends State<_Startup> {
  late final Future<Map<String, String>> _startup;
  PlayerViewModel? _viewModel;

  @override
  void initState() {
    super.initState();
    final completer = Completer<Map<String, String>>();
    _startup = completer.future;
    // 先让 Flutter 绘制启动界面，再初始化 media_kit。Android 9 上 media_kit
    // 可能需要等待 Activity 提供 Java VM，不能把这个等待放在 runApp 之前。
    WidgetsBinding.instance.addPostFrameCallback((_) async {
      try {
        MediaKit.ensureInitialized();
        completer.complete(await _loadBuiltInSources());
      } on Object catch (error, stackTrace) {
        completer.completeError(error, stackTrace);
      }
    });
  }

  @override
  Widget build(BuildContext context) {
    return FutureBuilder<Map<String, String>>(
      future: _startup,
      builder: (context, snapshot) {
        if (snapshot.connectionState != ConnectionState.done) {
          return const _StartupSplash();
        }
        if (snapshot.hasError) {
          return _StartupError(error: snapshot.error!);
        }
        final builtInSources = snapshot.data ?? const <String, String>{};
        _viewModel ??= PlayerViewModel(
          musicRepository: FileMusicRepository(),
          sourceRepository: MemorySourceRepository(
            storage: FileSourceStorage(),
            builtInScripts: builtInSources,
          ),
          onlineSearchService: MultiSourceOnlineSearchService(),
          windowLifecycleService: widget.windowService,
        )..load();
        return ChangeNotifierProvider.value(
          value: _viewModel!,
          child: const WcMusicApp(),
        );
      },
    );
  }

  @override
  void dispose() {
    _viewModel?.dispose();
    super.dispose();
  }
}

Future<Map<String, String>> _loadBuiltInSources() async {
  final builtInSources = <String, String>{};
  for (final asset in [
    'v261219/优质/三音源融合V9.9.9.js',
    'v261219/优质/星海音乐源 v3.2.23.js',
    'v261219/优质/独家音源-v9.js',
  ]) {
    try {
      final script = await rootBundle.loadString('assets/sources/$asset');
      final name = asset.split('/').last.replaceFirst(RegExp(r'\.js$'), '');
      builtInSources[name] = script;
    } on Object catch (error) {
      // 单个内置音源损坏时仍允许应用启动，其他音源继续可用。
      debugPrint('加载内置音源失败 $asset：$error');
    }
  }
  return builtInSources;
}

class _StartupSplash extends StatelessWidget {
  const _StartupSplash();

  @override
  Widget build(BuildContext context) {
    return const MaterialApp(
      debugShowCheckedModeBanner: false,
      home: Scaffold(
        backgroundColor: Color(0xFFF2EFE7),
        body: Center(child: CircularProgressIndicator()),
      ),
    );
  }
}

class _StartupError extends StatelessWidget {
  const _StartupError({required this.error});

  final Object error;

  @override
  Widget build(BuildContext context) {
    return MaterialApp(
      debugShowCheckedModeBanner: false,
      home: Scaffold(
        backgroundColor: const Color(0xFFF2EFE7),
        body: Center(
          child: Padding(
            padding: const EdgeInsets.all(24),
            child: Text('启动失败：$error'),
          ),
        ),
      ),
    );
  }
}
