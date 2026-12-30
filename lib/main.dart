import 'dart:async';
import 'dart:io';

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
import 'data/services/diagnostic_log.dart';
import 'data/services/player_service.dart';
import 'ui/features/player/player_view_model.dart';
import 'ui/features/player/android_media_handler.dart';

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  DiagnosticLog.initialize();
  LucideIcons.forceCompileTimeTreeShaking();
  final windowService = DesktopWindowService();
  final playerService = DeferredAudioPlayerService();
  runApp(_Startup(windowService: windowService, playerService: playerService));
}

class _Startup extends StatefulWidget {
  const _Startup({required this.windowService, required this.playerService});

  final DesktopWindowService windowService;
  final DeferredAudioPlayerService playerService;

  @override
  State<_Startup> createState() => _StartupState();
}

class _StartupState extends State<_Startup> {
  late final Map<String, String> _builtInSources;
  late final MemorySourceRepository _sourceRepository;
  late final PlayerViewModel _viewModel;
  AndroidMediaHandler? _mediaHandler;
  late final Future<void> _initialLoad;

  @override
  void initState() {
    super.initState();
    _builtInSources = <String, String>{};
    _sourceRepository = MemorySourceRepository(
      storage: FileSourceStorage(),
      builtInScripts: _builtInSources,
    );
    _viewModel = PlayerViewModel(
      musicRepository: FileMusicRepository(),
      sourceRepository: _sourceRepository,
      onlineSearchService: MultiSourceOnlineSearchService(),
      windowLifecycleService: widget.windowService,
      playerService: widget.playerService,
    );
    _initialLoad = _viewModel.load();
    if (Platform.isAndroid) unawaited(_viewModel.restoreFonts());
    WidgetsBinding.instance.addPostFrameCallback((_) async {
      DiagnosticLog.record('首帧完成');
      await _finishStartup();
    });
  }

  @override
  Widget build(BuildContext context) {
    return ChangeNotifierProvider.value(
      value: _viewModel,
      child: const WcMusicApp(),
    );
  }

  Future<void> _finishStartup() async {
    // 先把首帧交给系统，避免 Android 冷启动时显示黑屏。
    await Future<void>.delayed(const Duration(milliseconds: 80));
    try {
      await widget.windowService.initialize();
      DiagnosticLog.record('开始初始化播放器');
      MediaKit.ensureInitialized();
      await widget.playerService.initialize();
      if (!mounted) return;
      if (Platform.isAndroid) {
        _mediaHandler = AndroidMediaHandler(_viewModel);
        unawaited(_mediaHandler!.initialize());
      }
      DiagnosticLog.record('播放器初始化完成');
      final scripts = await _loadBuiltInSources();
      await _initialLoad;
      if (!mounted) return;
      _builtInSources.addAll(scripts);
      DiagnosticLog.record('开始校验 ${scripts.length} 个内置音源');
      await _sourceRepository.refreshBuiltInSources();
      if (!mounted) return;
      await _viewModel.reloadSources();
      DiagnosticLog.record('启动完成，已加载 ${_viewModel.sources.length} 个音源');
    } on Object catch (error, stack) {
      DiagnosticLog.failure('启动初始化', error, stack);
      debugPrint('后台启动初始化失败：$error');
    }
  }

  @override
  void dispose() {
    _mediaHandler?.dispose();
    _viewModel.dispose();
    super.dispose();
  }
}

Future<Map<String, String>> _loadBuiltInSources() async {
  final builtInSources = <String, String>{};
  final manifest = await AssetManifest.loadFromAssetBundle(rootBundle);
  for (final asset in manifest.listAssets()) {
    if (!asset.startsWith('assets/sources/') || !asset.endsWith('.js')) continue;
    try {
      final script = await rootBundle.loadString(asset);
      final name = asset.split('/').last.replaceFirst(RegExp(r'\.js$'), '');
      builtInSources[name] = script;
    } on Object catch (error) {
      // 单个内置音源损坏时仍允许应用启动，其他音源继续可用。
      debugPrint('加载内置音源失败 $asset：$error');
    }
  }
  return builtInSources;
}
