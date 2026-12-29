import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:provider/provider.dart';
import 'package:wcmusic/app.dart';
import 'package:wcmusic/data/repositories/memory_music_repository.dart';
import 'package:wcmusic/data/repositories/memory_source_repository.dart';
import 'package:wcmusic/data/services/native_core_bridge.dart';
import 'package:wcmusic/domain/models/lyric_line.dart';
import 'package:wcmusic/data/services/online_search_service.dart';
import 'package:wcmusic/data/services/track_download_service.dart';
import 'package:wcmusic/ui/core/remote_artwork.dart';
import 'package:wcmusic/ui/features/player/player_view_model.dart';
import 'package:wcmusic/ui/features/player/playback_controls.dart';
import 'package:wcmusic/ui/features/player/now_playing_view.dart';
import 'package:wcmusic/ui/features/player/player_bar.dart';
import 'package:wcmusic/domain/models/track.dart';

import 'test_support.dart';

class _PendingValidation extends NativeCoreBridge {
  final result = Completer<Map<String, dynamic>?>();

  @override
  Future<Map<String, dynamic>?> validateSourceAsync(String script) =>
      result.future;
}

void main() {
  testWidgets(
    'Android 设置中的日志按钮请求系统分享',
    (tester) async {
      const channel = MethodChannel('wcmusic/diagnostics');
      final messenger = tester.binding.defaultBinaryMessenger;
      final calls = <String>[];
      messenger.setMockMethodCallHandler(channel, (call) async {
        calls.add(call.method);
        return true;
      });
      addTearDown(() => messenger.setMockMethodCallHandler(channel, null));
      final model = PlayerViewModel(
        musicRepository: MemoryMusicRepository(),
        sourceRepository: MemorySourceRepository(),
        onlineSearchService: FakeOnlineSearchService(),
        playerService: FakePlayerService(),
      );
      addTearDown(model.dispose);
      await tester.pumpWidget(
        ChangeNotifierProvider.value(value: model, child: const WcMusicApp()),
      );
      await tester.tap(find.text('设置').first);
      await tester.pumpAndSettle();
      await tester.ensureVisible(find.text('日志'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('日志'));
      await tester.pumpAndSettle();
      expect(calls, ['share']);
    },
    variant: TargetPlatformVariant.only(TargetPlatform.android),
  );

  testWidgets('内置音源仍在校验时，手机底栏可以响应触摸', (tester) async {
    await tester.binding.setSurfaceSize(const Size(393, 852));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    final bridge = _PendingValidation();
    final scripts = <String, String>{};
    final repository = MemorySourceRepository(
      nativeCore: bridge,
      builtInScripts: scripts,
    );
    final model = PlayerViewModel(
      musicRepository: MemoryMusicRepository(initialTracks: testLibraryTracks),
      sourceRepository: repository,
      onlineSearchService: FakeOnlineSearchService(),
      playerService: FakePlayerService(),
    );
    addTearDown(model.dispose);
    await model.load();
    await tester.pumpWidget(
      ChangeNotifierProvider.value(value: model, child: const WcMusicApp()),
    );
    scripts['测试源'] = '/**\n * @name 测试源\n */';
    final refresh = repository.refreshBuiltInSources();
    await tester.pump();
    await tester.tap(find.text('搜索').first);
    await tester.pumpAndSettle();
    expect(find.text('在线搜索'), findsOneWidget);
    expect(await repository.loadSources(), isEmpty);
    bridge.result.complete(null);
    await refresh;
    await model.reloadSources();
    await tester.pumpAndSettle();
    expect(model.sources.single.name, '测试源');
    expect(find.text('在线搜索'), findsOneWidget);
  });

  testWidgets('renders the music workspace', (tester) async {
    final viewModel = PlayerViewModel(
      musicRepository: MemoryMusicRepository(initialTracks: testLibraryTracks),
      sourceRepository: MemorySourceRepository(),
      onlineSearchService: FakeOnlineSearchService(),
      playerService: FakePlayerService(),
    );
    await viewModel.load();
    await tester.pumpWidget(
      ChangeNotifierProvider.value(value: viewModel, child: const WcMusicApp()),
    );
    await tester.pumpAndSettle();

    expect(find.text('让声音自然生长'), findsOneWidget);
    expect(find.text('Seedling'), findsWidgets);
  });

  testWidgets('opens online search and displays results', (tester) async {
    const result = Track(
      id: 'online-1',
      title: '在线晴天',
      artist: '测试歌手',
      album: '云端专辑',
      duration: Duration(minutes: 4),
      uri: 'https://audio.example/preview.m4a',
      source: TrackSource.custom,
    );
    final searchService = FakeOnlineSearchService(const [result]);
    final player = FakePlayerService();
    final downloader = _FakeCacheDownloader();
    final viewModel = PlayerViewModel(
      musicRepository: MemoryMusicRepository(initialTracks: testLibraryTracks),
      sourceRepository: MemorySourceRepository(),
      onlineSearchService: searchService,
      playerService: player,
      downloadService: downloader,
    );
    await viewModel.load();
    await tester.pumpWidget(
      ChangeNotifierProvider.value(value: viewModel, child: const WcMusicApp()),
    );
    await tester.pumpAndSettle();

    await tester.tap(find.text('搜索').first);
    await tester.pumpAndSettle();
    expect(find.text('在线搜索'), findsOneWidget);

    await viewModel.searchOnline('晴天');
    await tester.pumpAndSettle();
    expect(find.text('在线晴天'), findsOneWidget);
    expect(find.text('测试歌手'), findsOneWidget);

    await tester.tap(find.text('在线晴天'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 50));
    expect(viewModel.current?.id, result.id);
    expect(player.playedTrack?.id, result.id);

    await tester.tap(find.text('QQ 音乐'));
    await tester.pump(const Duration(milliseconds: 400));
    expect(searchService.lastChannel, OnlineSearchChannel.qqMusic);
  });

  testWidgets('favorites an online search result from the right-click menu', (
    tester,
  ) async {
    const result = Track(
      id: 'online-favorite',
      title: '可收藏在线歌曲',
      artist: '测试歌手',
      album: '云端专辑',
      duration: Duration(minutes: 4),
      uri: 'https://audio.example/preview.m4a',
      source: TrackSource.custom,
    );
    final repository = MemoryMusicRepository();
    final viewModel = PlayerViewModel(
      musicRepository: repository,
      sourceRepository: MemorySourceRepository(),
      onlineSearchService: FakeOnlineSearchService(const [result]),
      playerService: FakePlayerService(),
    );
    await viewModel.load();
    await viewModel.createFolder('在线收藏');
    await tester.pumpWidget(
      ChangeNotifierProvider.value(value: viewModel, child: const WcMusicApp()),
    );
    await tester.pumpAndSettle();

    await tester.tap(find.text('搜索').first);
    await tester.pumpAndSettle();
    await viewModel.searchOnline('收藏');
    await tester.pumpAndSettle();
    await tester.tap(find.text('可收藏在线歌曲'), buttons: kSecondaryMouseButton);
    await tester.pumpAndSettle();
    await tester.tap(find.text('收藏到 在线收藏'));
    await tester.pumpAndSettle();

    expect(viewModel.folders.single.trackIds, contains(result.id));
    expect(await repository.loadTracks(), contains(result));
  });

  testWidgets('downloads the selected song from its right-click menu', (
    tester,
  ) async {
    const result = Track(
      id: 'right-click-download',
      title: '右键下载歌曲',
      artist: '测试歌手',
      album: '云端专辑',
      duration: Duration(minutes: 4),
      uri: 'https://audio.example/right-click.mp3',
      source: TrackSource.custom,
    );
    final downloader = _FakeCacheDownloader();
    final viewModel = PlayerViewModel(
      musicRepository: MemoryMusicRepository(),
      sourceRepository: MemorySourceRepository(),
      onlineSearchService: FakeOnlineSearchService(const [result]),
      playerService: FakePlayerService(),
      downloadService: downloader,
    );
    await viewModel.load();
    await tester.pumpWidget(
      ChangeNotifierProvider.value(value: viewModel, child: const WcMusicApp()),
    );
    await tester.pumpAndSettle();

    await tester.tap(find.text('搜索').first);
    await tester.pumpAndSettle();
    await viewModel.searchOnline('下载');
    await tester.pumpAndSettle();
    await tester.tap(find.text('右键下载歌曲'), buttons: kSecondaryMouseButton);
    await tester.pumpAndSettle();
    await tester.tap(find.text('下载 · 原始音质'));
    await tester.pumpAndSettle();

    expect(downloader.downloadedTrack, result);
    expect(viewModel.current, isNull);
  });

  testWidgets('home shows covers for platform playlists and new tracks', (
    tester,
  ) async {
    const platformPlaylist = PlatformPlaylist(
      id: 'playlist-cover',
      name: '热门歌单',
      artworkUri: 'https://image.example/playlist.jpg',
      url: 'https://music.example/playlist-cover',
      platform: '网易云音乐',
    );
    const newTrack = Track(
      id: 'new-cover',
      title: '封面新曲',
      artist: '封面歌手',
      album: '封面专辑',
      duration: Duration(minutes: 3),
      uri: '',
      artworkUri: 'https://image.example/track.jpg',
    );
    final viewModel = PlayerViewModel(
      musicRepository: MemoryMusicRepository(),
      sourceRepository: MemorySourceRepository(),
      onlineSearchService: FakeOnlineSearchService(
        const [],
        const [platformPlaylist],
        const [newTrack],
      ),
      playerService: FakePlayerService(),
    );
    await viewModel.load();
    await tester.pumpWidget(
      ChangeNotifierProvider.value(value: viewModel, child: const WcMusicApp()),
    );
    await tester.pumpAndSettle();

    expect(find.text('热门歌单'), findsOneWidget);
    expect(find.text('封面新曲'), findsOneWidget);
    expect(find.byType(RemoteArtwork), findsNWidgets(2));
  });

  testWidgets('opens rankings and displays tracks from the selected platform', (
    tester,
  ) async {
    const ranking = PlatformRanking(
      id: 'rank-1',
      name: '酷我热歌榜',
      channel: OnlineSearchChannel.kuwo,
    );
    const rankingTrack = Track(
      id: 'kw-rank-song',
      title: '榜单测试歌曲',
      artist: '榜单歌手',
      album: '榜单专辑',
      duration: Duration(minutes: 3),
      uri: 'https://audio.example/rank.mp3',
      source: TrackSource.kw,
      sourceId: 'rank-song',
    );
    final viewModel = PlayerViewModel(
      musicRepository: MemoryMusicRepository(),
      sourceRepository: MemorySourceRepository(),
      onlineSearchService: FakeOnlineSearchService(
        const [],
        const [],
        const [],
        const {},
        null,
        const {
          OnlineSearchChannel.kuwo: [ranking],
        },
        const {
          'rank-1': [rankingTrack],
        },
      ),
      playerService: FakePlayerService(),
      downloadService: _FakeCacheDownloader(),
    );
    await viewModel.load();
    await tester.pumpWidget(
      ChangeNotifierProvider.value(value: viewModel, child: const WcMusicApp()),
    );
    await tester.pumpAndSettle();

    await tester.tap(find.text('榜单').first);
    await tester.pumpAndSettle();

    expect(find.text('排行榜'), findsOneWidget);
    expect(find.text('酷我热歌榜'), findsWidgets);
    expect(find.text('榜单测试歌曲'), findsOneWidget);
  });

  testWidgets('favorites a library track into a folder from the menu', (
    tester,
  ) async {
    final viewModel = PlayerViewModel(
      musicRepository: MemoryMusicRepository(initialTracks: testLibraryTracks),
      sourceRepository: MemorySourceRepository(),
      onlineSearchService: FakeOnlineSearchService(),
      playerService: FakePlayerService(),
    );
    await viewModel.load();
    await viewModel.createFolder('我的收藏');
    await tester.pumpWidget(
      ChangeNotifierProvider.value(value: viewModel, child: const WcMusicApp()),
    );
    await tester.pumpAndSettle();

    await tester.tap(find.text('曲库').first);
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('更多').first);
    await tester.pumpAndSettle();
    await tester.tap(find.text('收藏到 我的收藏'));
    await tester.pumpAndSettle();

    expect(
      viewModel.folders.single.trackIds,
      contains(testLibraryTracks.first.id),
    );
  });

  testWidgets('favorites a platform playlist from the home view', (
    tester,
  ) async {
    const platformPlaylist = PlatformPlaylist(
      id: 'playlist-42',
      name: '今日热门',
      artworkUri: '',
      url: 'https://music.example/playlist-42',
      platform: '网易云音乐',
    );
    const playlistTrack = Track(
      id: 'apple-7',
      title: '歌单歌曲',
      artist: '歌手',
      album: '专辑',
      duration: Duration(minutes: 3),
      uri: 'https://audio.example/preview.m4a',
    );
    final viewModel = PlayerViewModel(
      musicRepository: MemoryMusicRepository(),
      sourceRepository: MemorySourceRepository(),
      onlineSearchService: FakeOnlineSearchService(
        const [],
        const [platformPlaylist],
        const [],
        const {
          'playlist-42': [playlistTrack],
        },
      ),
      playerService: FakePlayerService(),
    );
    await viewModel.load();
    await viewModel.createFolder('歌单收藏');
    await tester.pumpWidget(
      ChangeNotifierProvider.value(value: viewModel, child: const WcMusicApp()),
    );
    await tester.pumpAndSettle();

    await tester.tap(find.text('今日热门').first);
    await tester.pumpAndSettle();
    expect(find.text('歌单歌曲'), findsOneWidget);
    expect(find.byTooltip('打开平台页面'), findsOneWidget);
    await tester.tap(find.byTooltip('关闭'));
    await tester.pumpAndSettle();

    await tester.tap(find.byTooltip('收藏并载入歌曲'));
    await tester.pumpAndSettle();

    expect(viewModel.playlists.single.name, '今日热门');
    expect(viewModel.playlists.single.externalUrl, platformPlaylist.url);
    expect(viewModel.playlists.single.tracks, const [playlistTrack]);
    expect(find.byTooltip('取消收藏'), findsOneWidget);

    await tester.tap(find.text('歌单').first);
    await tester.pumpAndSettle();
    await tester.tap(find.text('今日热门'));
    await tester.pumpAndSettle();
    expect(find.text('歌单歌曲'), findsOneWidget);

    await tester.tap(find.text('歌单歌曲'), buttons: kSecondaryMouseButton);
    await tester.pumpAndSettle();
    await tester.tap(find.text('收藏到 歌单收藏'));
    await tester.pumpAndSettle();
    expect(viewModel.folders.single.trackIds, contains(playlistTrack.id));

    await tester.tap(find.text('歌单歌曲'));
    await tester.pump(const Duration(milliseconds: 500));
    expect(viewModel.current, playlistTrack);
  });

  testWidgets('shows progress and volume controls while playing', (
    tester,
  ) async {
    tester.platformDispatcher.accessibilityFeaturesTestValue =
        const FakeAccessibilityFeatures(disableAnimations: true);
    addTearDown(tester.platformDispatcher.clearAccessibilityFeaturesTestValue);
    final viewModel = PlayerViewModel(
      musicRepository: MemoryMusicRepository(initialTracks: testLibraryTracks),
      sourceRepository: MemorySourceRepository(),
      onlineSearchService: FakeOnlineSearchService(),
      playerService: FakePlayerService(),
    );
    await viewModel.load();
    await viewModel.playTrack(viewModel.tracks.first);
    await tester.pumpWidget(
      ChangeNotifierProvider.value(value: viewModel, child: const WcMusicApp()),
    );
    await tester.pumpAndSettle();

    expect(find.byType(PlaybackProgress), findsOneWidget);
    await tester.tap(find.byType(PlayerBar));
    await tester.pumpAndSettle();

    expect(find.byType(NowPlayingView), findsOneWidget);
    expect(find.byKey(const ValueKey("amll-backdrop")), findsOneWidget);
    expect(find.byTooltip('关闭聚焦播放'), findsOneWidget);
    expect(find.byType(VolumeControl), findsOneWidget);
    expect(find.byType(PlaybackProgress), findsOneWidget);
    expect(find.byKey(const ValueKey('floatingLyricsToggle')), findsWidgets);
  });

  testWidgets(
    'portrait player keeps remote artwork above synchronized lyrics',
    (tester) async {
      tester.view.devicePixelRatio = 1;
      tester.view.physicalSize = const Size(393, 853);
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      final model = PlayerViewModel(
        musicRepository: MemoryMusicRepository(),
        sourceRepository: MemorySourceRepository(),
        onlineSearchService: FakeOnlineSearchService(),
        playerService: FakePlayerService(),
      );
      addTearDown(model.dispose);
      model.current = testLibraryTracks.first.copyWith(
        artworkUri: 'https://example.org/art.jpg',
      );
      model.lyrics = List.generate(
        10,
        (i) => LyricLine(
          time: Duration(seconds: 4 * i),
          text: i == 0 ? '星河入梦' : '第$i句',
          translation: i.isOdd
              ? 'A translation that wraps over multiple lines'
              : null,
        ),
      );
      await model.seek(2000);
      await tester.pumpWidget(
        ChangeNotifierProvider.value(
          value: model,
          child: const MaterialApp(home: NowPlayingView()),
        ),
      );
      await tester.pump();
      final cover = find.descendant(
        of: find.byType(Hero),
        matching: find.byType(RemoteArtwork),
      );
      final rect = tester.getRect(cover);
      expect(rect.width, greaterThan(200));
      expect(rect.width, rect.height);
      expect(
        find.ancestor(of: cover, matching: find.byType(ClipRRect)),
        findsOneWidget,
      );
      expect(
        rect.bottom,
        lessThan(tester.getTopLeft(find.byType(SingleChildScrollView)).dy),
      );
      final line = tester.widget<Text>(find.text('星河入梦'));
      final spans = (line.textSpan! as TextSpan).children!;
      expect(spans.first.style!.color, Colors.white);
      expect(spans.last.style!.color, Colors.white54);
      final last = find.text('第9句');
      final start = tester.getTopLeft(last).dy;
      await model.seek(37000);
      await tester.pump();
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 160));
      final during = tester.getTopLeft(last).dy;
      await tester.pump(const Duration(milliseconds: 400));
      expect(during, lessThan(start));
      expect(during, greaterThan(tester.getTopLeft(last).dy));
      expect(last.hitTestable(), findsOneWidget);
      tester.view.physicalSize = const Size(360, 640);
      tester.platformDispatcher.textScaleFactorTestValue = 1.4;
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      await tester.pump();
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 500));
      expect(last.hitTestable(), findsOneWidget);
      expect(
        tester.getBottomLeft(find.byTooltip('关闭聚焦播放')).dy,
        lessThan(tester.getTopLeft(find.byType(PlaybackProgress)).dy),
      );
      expect(find.byType(Slider).hitTestable(), findsNWidgets(2));
      await tester.drag(
        find.byType(SingleChildScrollView),
        const Offset(0, 120),
      );
      await tester.pump();
      await tester.tap(find.byTooltip('跟随播放进度'));
      await tester.pump();
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 500));
      expect(last.hitTestable(), findsOneWidget);
      expect(find.byTooltip('跟随播放进度'), findsNothing);
    },
  );

  testWidgets('offers three qualities for an online track download', (
    tester,
  ) async {
    const track = Track(
      id: 'quality-menu',
      title: '音质菜单',
      artist: '测试歌手',
      album: '测试专辑',
      duration: Duration(minutes: 3),
      uri: 'https://audio.example/preview.mp3',
      source: TrackSource.wy,
      sourceId: 'quality-menu-42',
    );
    final viewModel = PlayerViewModel(
      musicRepository: MemoryMusicRepository(initialTracks: const [track]),
      sourceRepository: MemorySourceRepository(),
      onlineSearchService: FakeOnlineSearchService(),
      playerService: FakePlayerService(),
      downloadService: _FakeCacheDownloader(),
    );
    addTearDown(viewModel.dispose);
    await viewModel.load();
    await viewModel.playTrack(track);
    await tester.pumpWidget(
      ChangeNotifierProvider.value(
        value: viewModel,
        child: const MaterialApp(home: Scaffold(body: DownloadButton())),
      ),
    );

    await tester.tap(find.byTooltip('选择音质并下载'));
    await tester.pumpAndSettle();

    expect(find.text('标准 128k'), findsOneWidget);
    expect(find.text('高品 320k'), findsOneWidget);
    expect(find.text('无损 flac'), findsOneWidget);
  });

  testWidgets('shows an original-quality option for a local track download', (
    tester,
  ) async {
    final viewModel = PlayerViewModel(
      musicRepository: MemoryMusicRepository(initialTracks: testLibraryTracks),
      sourceRepository: MemorySourceRepository(),
      onlineSearchService: FakeOnlineSearchService(),
      playerService: FakePlayerService(),
    );
    addTearDown(viewModel.dispose);
    await viewModel.load();
    await viewModel.playTrack(viewModel.tracks.first);
    await tester.pumpWidget(
      ChangeNotifierProvider.value(
        value: viewModel,
        child: const MaterialApp(home: Scaffold(body: DownloadButton())),
      ),
    );

    await tester.tap(find.byTooltip('选择音质并下载'));
    await tester.pumpAndSettle();

    expect(find.text('原始音质（由音源决定）'), findsOneWidget);
  });
}

class _FakeCacheDownloader extends TrackDownloadService {
  Track? downloadedTrack;

  @override
  Future<String> download(
    Track track, {
    String fallbackExtension = '.mp3',
    required void Function(double progress) onProgress,
  }) async {
    downloadedTrack = track;
    onProgress(1);
    return 'D:/music/${track.id}$fallbackExtension';
  }

  @override
  Future<String> downloadToCache(
    Track track, {
    String fallbackExtension = '.mp3',
    required void Function(double progress) onProgress,
    bool Function()? shouldCancel,
  }) async => 'C:/cache/${track.id}.mp3';
}
