import '../../../data/services/amll_settings.dart';
import 'dart:async';
import '../../../data/services/font_library.dart';
import '../../../domain/models/multitrack.dart';
import '../../../data/services/dav_service.dart';
import 'dart:math';

import 'package:flutter/foundation.dart';

import '../../../data/services/audio_effect_settings_store.dart';
import '../../../data/services/diagnostic_log.dart';
import '../../../data/services/player_service.dart';
import '../../../data/services/online_search_service.dart';
import '../../../data/services/desktop_window_service.dart';
import '../../../data/services/floating_lyrics_service.dart';
import '../../../data/services/lyric_service.dart';
import '../../../data/services/track_download_service.dart';
import '../../../domain/models/lyric_line.dart';
import '../../../domain/models/lyrics_overlay_style.dart';
import '../../../domain/models/music_folder.dart';
import '../../../domain/models/playback_mode.dart';
import '../../../domain/models/playback_quality.dart';
import '../../../domain/models/source_import_result.dart';
import '../../../domain/models/track.dart';
import '../../../domain/repositories/music_repository.dart';
import '../../../domain/repositories/source_repository.dart';

enum PlaybackPhase { idle, loading, ready }

class PlayerViewModel extends ChangeNotifier {
  static const _sourceResolveTimeout = Duration(seconds: 10);

  PlayerViewModel({
    required this.musicRepository,
    required this.sourceRepository,
    OnlineSearchService? onlineSearchService,
    this.windowLifecycleService,
    AudioPlayerService? playerService,
    LyricService? lyricService,
    FloatingLyricsService? floatingLyricsService,
    TrackDownloadService? downloadService,
    AudioEffectSettingsStore? audioEffectSettingsStore,
    FontLibrary? fontLibrary,
  }) : fonts = fontLibrary ?? FontLibrary(),
       onlineSearchService =
           onlineSearchService ?? MultiSourceOnlineSearchService(),
       playerService = playerService ?? PlayerService(),
       audioEffectSettingsStore =
           audioEffectSettingsStore ?? FileAudioEffectSettingsStore(),
       lyricService = lyricService ?? OnlineLyricService(),
       floatingLyricsService =
           floatingLyricsService ?? PlatformFloatingLyricsService(),
       downloadService = downloadService ?? TrackDownloadService() {
    this.floatingLyricsService.setLockChangedCallback((locked) {
      if (lyricsStyle.locked == locked) return;
      lyricsStyle = lyricsStyle.copyWith(locked: locked);
      notifyListeners();
    });
    _playingSubscription = this.playerService.playing.listen((value) {
      isPlaying = value;
      notifyListeners();
    });
    _positionSubscription = this.playerService.position.listen((value) {
      position = value;
      _syncLyrics(value);
      notifyListeners();
    });
    _durationSubscription = this.playerService.duration.listen((value) {
      duration = value > Duration.zero
          ? value
          : current?.duration ?? Duration.zero;
      notifyListeners();
    });
    _volumeSubscription = this.playerService.volume.listen((value) {
      volume = value.clamp(0.0, 1.0);
      notifyListeners();
    });
    _completedSubscription = this.playerService.completed.listen((_) {
      unawaited(_handleCompleted());
    });
    _errorSubscription = this.playerService.errors.listen((error) {
      DiagnosticLog.record('播放器报告错误');
      if (error == mixUnavailable) {
        message = error;
        notifyListeners();
        return;
      }
      message = current?.source == TrackSource.webDav
          ? '网络曲库播放失败，请检查连接和权限'
          : '播放失败：$error';
      notifyListeners();
    });
  }

  final FontLibrary fonts;
  String? get appFont => fonts.selected(FontTarget.app)?.family;
  String? get lyricsFont => fonts.selected(FontTarget.lyrics)?.family;
  LyricsOverlayStyle get _overlayStyle {
    final font = fonts.selected(FontTarget.lyrics);
    return font == null
        ? lyricsStyle
        : lyricsStyle.copyWith(fontFamily: font.path);
  }

  Future<void> restoreFonts() async {
    await fonts.restore();
    if (_fontsDisposed) return;
    notifyListeners();
    if (floatingLyricsEnabled) await _refreshOverlayFont();
  }

  Future<void> _refreshOverlayFont() async {
    try {
      await floatingLyricsService.setStyle(_overlayStyle);
    } on Object catch (error) {
      if (_fontsDisposed) return;
      message = '更新悬浮歌词字体失败：$error';
      notifyListeners();
    }
  }

  bool _fontsDisposed = false;
  Future<void> selectFont(FontTarget target, LocalFont? font) async {
    await fonts.select(target, font);
    if (_fontsDisposed) return;
    notifyListeners();
    if (target == FontTarget.lyrics && floatingLyricsEnabled) {
      await _refreshOverlayFont();
    }
  }

  final MusicRepository musicRepository;
  final SourceRepository sourceRepository;
  final OnlineSearchService onlineSearchService;
  final WindowLifecycleService? windowLifecycleService;
  final AudioPlayerService playerService;
  final AudioEffectSettingsStore audioEffectSettingsStore;
  final LyricService lyricService;
  final FloatingLyricsService floatingLyricsService;
  final TrackDownloadService downloadService;
  AmllSettings amll = const AmllSettings();
  Future<void> _loadAmll() async {
    final value = await AmllSettings.load();
    if (!_disposed) {
      amll = value;
      notifyListeners();
    }
  }

  Future<void> setAmll(AmllSettings value) async {
    amll = value;
    notifyListeners();
    try {
      await value.save();
    } catch (_) {
      if (!_disposed) {
        message = '播放动画设置保存失败';
        notifyListeners();
      }
    }
  }

  List<Track> tracks = const [];
  List<Playlist> playlists = const [];
  List<MusicFolder> folders = const [];
  String? selectedFolderId;
  List<SourceScript> sources = const [];
  String? selectedSourceId;
  Track? current;
  bool isLoading = true;
  bool isPlaying = false;
  PlaybackPhase playbackPhase = PlaybackPhase.idle;
  Duration position = Duration.zero;
  Duration duration = Duration.zero;
  Duration buffered = Duration.zero;
  double volume = 1;
  double _volumeBeforeMute = .8;
  String? message;
  bool floatingLyricsEnabled = false;
  Multitrack mix = const Multitrack();
  Future<void> _saveMix = Future.value();

  Future<void> setMix(Multitrack next) async {
    final service = playerService;
    if (service is! MultitrackPlayer) return;
    mix = next;
    notifyListeners();
    try {
      await (service as MultitrackPlayer).setMultitrack(next);
    } on Object catch (error) {
      message = '更新多轨音效失败：$error';
      notifyListeners();
    }
  }

  Future<void> saveMix() {
    final current = mix;
    return _saveMix = _saveMix
        .then((_) => audioEffectSettingsStore.saveMix(current))
        .catchError((Object error) {
          message = '保存多轨音效失败：$error';
          notifyListeners();
        });
  }

  bool spatialAudioEnabled = false;
  LyricsOverlayStyle lyricsStyle = const LyricsOverlayStyle();
  PlaybackMode playbackMode = PlaybackMode.listLoop;
  PlaybackQuality playbackQuality = PlaybackQuality.high;
  bool songSourceFallback = true;
  bool isDownloading = false;
  double? downloadProgress;
  List<LyricLine> lyrics = const [];
  String lyricsStatus = '正在加载歌词…';
  int currentLyricIndex = -1;
  late bool backgroundPlayback = windowLifecycleService?.closeToTray ?? true;
  String query = '';
  String onlineQuery = '';
  int onlineSearchPage = 1;
  static const int onlineSearchPageSize = 30;
  OnlineSearchChannel onlineSearchChannel = OnlineSearchChannel.kuwo;
  List<Track> onlineResults = const [];
  List<PlatformPlaylist> platformPlaylists = const [];
  List<PlatformPlaylist> _platformPlaylistCatalog = const [];
  final Set<String> loadingPlatformPlaylistIds = {};
  final Map<String, List<Track>> _platformPlaylistTrackCache = {};
  List<Track> recentTracks = const [];
  List<Track> _recentTrackCatalog = const [];
  bool isLoadingPlatformPlaylists = false;
  String? platformPlaylistError;
  bool isLoadingRecentTracks = false;
  String? recentTracksError;
  bool isSearchingOnline = false;
  bool isImportingSources = false;
  String? onlineSearchError;
  OnlineSearchChannel rankingChannel = OnlineSearchChannel.kuwo;
  List<PlatformRanking> rankings = const [];
  PlatformRanking? selectedRanking;
  List<Track> rankingTracks = const [];
  bool isLoadingRankings = false;
  bool isLoadingRankingTracks = false;
  String? rankingsError;
  int _rankingListGeneration = 0;
  int _rankingTrackGeneration = 0;
  int _searchGeneration = 0;
  int _lyricGeneration = 0;
  int _playGeneration = 0;
  bool _disposed = false;
  final Map<Timer, Completer<dynamic>> _playbackTimeouts = {};
  StreamSubscription<bool>? _playingSubscription;
  StreamSubscription<Duration>? _positionSubscription;
  StreamSubscription<Duration>? _durationSubscription;
  StreamSubscription<double>? _volumeSubscription;
  StreamSubscription<void>? _completedSubscription;
  StreamSubscription<String>? _errorSubscription;

  Duration get playbackDuration =>
      duration > Duration.zero ? duration : current?.duration ?? Duration.zero;

  SourceScript? get selectedSource {
    for (final source in sources) {
      if (source.id == selectedSourceId) return source;
    }
    return null;
  }

  bool get isAggregateSourceMode => selectedSource == null;

  List<String> downloadQualityValues(Track track) {
    if (track.source == TrackSource.webDav ||
        track.source == TrackSource.local) {
      return const [];
    }
    final sourceKey = track.source.name;
    final candidates = selectedSource == null ? sources : [selectedSource!];
    final qualities = <String>{};
    var hasUnspecifiedQualities = false;
    for (final source in candidates) {
      final sourceQualities = source.qualitiesFor(sourceKey);
      if (sourceQualities.isEmpty) {
        hasUnspecifiedQualities = true;
      } else {
        qualities.addAll(sourceQualities);
      }
    }
    if (qualities.isEmpty || hasUnspecifiedQualities) {
      qualities.addAll(PlaybackQuality.values.map((item) => item.sourceValue));
    }
    const order = ['128k', '192k', '320k', 'flac', 'ape', 'wav'];
    final ordered = qualities.toList();
    ordered.sort((left, right) {
      final leftIndex = order.indexOf(left);
      final rightIndex = order.indexOf(right);
      if (leftIndex < 0 && rightIndex < 0) return left.compareTo(right);
      if (leftIndex < 0) return 1;
      if (rightIndex < 0) return -1;
      return leftIndex.compareTo(rightIndex);
    });
    return ordered;
  }

  String downloadQualityLabel(String value) => switch (value) {
    '128k' => '标准 128k',
    '320k' => '高品 320k',
    'flac' => '无损 flac',
    'flac24bit' => '无损 24bit flac',
    'hires' => 'Hi-Res',
    'ape' => '无损 ape',
    'wav' => '无损 wav',
    _ => value,
  };

  Set<String> get _activeSourceKeys {
    final selected = selectedSource;
    if (selected != null) return selected.sourceKeys.toSet();
    return sources.expand((source) => source.sourceKeys).toSet();
  }

  Future<void> load() async {
    isLoading = true;
    notifyListeners();
    try {
      tracks = await musicRepository.loadTracks();
      playlists = await musicRepository.loadPlaylists();
      folders = await musicRepository.loadFolders();
      sources = await sourceRepository.loadSources();
      selectedSourceId = await sourceRepository.loadSelectedSourceId();
      await _loadSpatialAudioSetting();
      final initial = mix;
      final saved = await audioEffectSettingsStore.loadMix();
      if (identical(initial, mix)) await setMix(saved);
      songSourceFallback = await audioEffectSettingsStore
          .loadSongSourceFallback();
      unawaited(refreshPlatformPlaylists());
      unawaited(refreshRecentTracks());
      unawaited(_upgradeEmptyPlatformFavorites());
      unawaited(_loadLyricsStyle());
      unawaited(_loadAmll());
    } on Object catch (error) {
      DiagnosticLog.failure('载入音乐数据', error);
      message = '载入音乐数据失败：$error';
    } finally {
      isLoading = false;
      notifyListeners();
    }
  }

  Future<void> reloadSources() async {
    try {
      sources = await sourceRepository.loadSources();
      selectedSourceId = await sourceRepository.loadSelectedSourceId();
      notifyListeners();
    } on Object catch (error) {
      DiagnosticLog.failure('载入音源', error);
      message = '载入音源失败：$error';
      notifyListeners();
    }
  }

  Future<void> refreshPlatformPlaylists() async {
    isLoadingPlatformPlaylists = true;
    platformPlaylistError = null;
    notifyListeners();
    try {
      _platformPlaylistCatalog = await onlineSearchService.discoverPlaylists();
      shufflePlatformPlaylists();
    } on Object catch (_) {
      platformPlaylistError = '平台歌单暂时不可用';
    } finally {
      isLoadingPlatformPlaylists = false;
      notifyListeners();
    }
  }

  void shufflePlatformPlaylists() {
    final shuffled = [..._platformPlaylistCatalog];
    if (shuffled.length > 4) shuffled.shuffle(Random());
    platformPlaylists = shuffled.take(4).toList(growable: false);
    notifyListeners();
  }

  String _platformPlaylistId(PlatformPlaylist playlist) =>
      'platform-${playlist.platform}-${playlist.id}';

  bool isPlatformPlaylistFavorite(PlatformPlaylist playlist) =>
      playlists.any((item) => item.id == _platformPlaylistId(playlist));

  bool isPlatformPlaylistLoading(PlatformPlaylist playlist) =>
      loadingPlatformPlaylistIds.contains(_platformPlaylistId(playlist));

  Future<List<Track>?> loadPlatformPlaylistTracks(
    PlatformPlaylist playlist,
  ) async {
    final id = _platformPlaylistId(playlist);
    final cached = _platformPlaylistTrackCache[id];
    if (cached != null) return cached;
    if (loadingPlatformPlaylistIds.contains(id)) return null;
    loadingPlatformPlaylistIds.add(id);
    message = null;
    notifyListeners();
    try {
      final loaded = await onlineSearchService.discoverPlaylistTracks(playlist);
      if (loaded.isEmpty) throw StateError('歌单暂时没有可查看的歌曲');
      _platformPlaylistTrackCache[id] = loaded;
      return loaded;
    } on Object catch (error) {
      message = '载入歌单失败：$error';
      return null;
    } finally {
      loadingPlatformPlaylistIds.remove(id);
      notifyListeners();
    }
  }

  Future<void> togglePlatformPlaylistFavorite(PlatformPlaylist playlist) async {
    final id = _platformPlaylistId(playlist);
    if (loadingPlatformPlaylistIds.contains(id)) return;
    try {
      if (isPlatformPlaylistFavorite(playlist)) {
        await musicRepository.deletePlaylist(id);
        message = '已取消收藏 ${playlist.name}';
      } else {
        final tracks =
            await loadPlatformPlaylistTracks(playlist) ?? const <Track>[];
        if (tracks.isEmpty) throw StateError('歌单暂无可播放歌曲');
        await musicRepository.savePlaylist(
          Playlist(
            id: id,
            name: playlist.name,
            tracks: tracks,
            artworkUri: playlist.artworkUri,
            externalUrl: playlist.url,
            platform: playlist.platform,
          ),
        );
        message = '已收藏 ${playlist.name}，共 ${tracks.length} 首可播放歌曲';
      }
      playlists = await musicRepository.loadPlaylists();
    } on Object catch (error) {
      message = '更新歌单收藏失败：$error';
    } finally {
      loadingPlatformPlaylistIds.remove(id);
    }
    notifyListeners();
  }

  Future<void> _upgradeEmptyPlatformFavorites() async {
    final pending = playlists
        .where(
          (playlist) => playlist.isPlatformFavorite && playlist.tracks.isEmpty,
        )
        .toList(growable: false);
    for (final saved in pending) {
      final url = saved.externalUrl;
      if (url == null) continue;
      final uri = Uri.tryParse(url);
      if (uri == null || uri.pathSegments.isEmpty) continue;
      final platformPlaylist = PlatformPlaylist(
        id: uri.pathSegments.last,
        name: saved.name,
        artworkUri: saved.artworkUri ?? '',
        url: url,
        platform: saved.platform ?? '网易云音乐',
      );
      loadingPlatformPlaylistIds.add(saved.id);
      notifyListeners();
      try {
        final tracks = await onlineSearchService.discoverPlaylistTracks(
          platformPlaylist,
        );
        if (tracks.isEmpty) continue;
        final latest = await musicRepository.loadPlaylists();
        if (!latest.any((playlist) => playlist.id == saved.id)) continue;
        await musicRepository.savePlaylist(
          Playlist(
            id: saved.id,
            name: saved.name,
            tracks: tracks,
            artworkUri: saved.artworkUri,
            externalUrl: saved.externalUrl,
            platform: saved.platform,
          ),
        );
        playlists = await musicRepository.loadPlaylists();
        notifyListeners();
      } on Object {
        continue;
      } finally {
        loadingPlatformPlaylistIds.remove(saved.id);
        notifyListeners();
      }
    }
  }

  Future<void> removeSavedPlaylist(Playlist playlist) async {
    try {
      await musicRepository.deletePlaylist(playlist.id);
      playlists = await musicRepository.loadPlaylists();
      message = '已取消收藏 ${playlist.name}';
    } on Object catch (error) {
      message = '取消歌单收藏失败：$error';
    }
    notifyListeners();
  }

  Future<void> refreshRecentTracks() async {
    isLoadingRecentTracks = true;
    recentTracksError = null;
    notifyListeners();
    try {
      _recentTrackCatalog = await onlineSearchService.discoverNewTracks();
      shuffleRecentTracks();
    } on Object catch (_) {
      recentTracksError = '新曲推荐暂时不可用';
    } finally {
      isLoadingRecentTracks = false;
      notifyListeners();
    }
  }

  void shuffleRecentTracks() {
    final shuffled = [..._recentTrackCatalog];
    if (shuffled.length > 4) shuffled.shuffle(Random());
    recentTracks = shuffled.take(4).toList(growable: false);
    notifyListeners();
  }

  Future<void> loadRankings(OnlineSearchChannel channel) async {
    final generation = ++_rankingListGeneration;
    _rankingTrackGeneration++;
    rankingChannel = channel;
    rankings = const [];
    selectedRanking = null;
    rankingTracks = const [];
    rankingsError = null;
    isLoadingRankings = true;
    notifyListeners();
    try {
      final loaded = await onlineSearchService.loadRankings(channel);
      if (generation != _rankingListGeneration) return;
      rankings = loaded;
      if (loaded.isNotEmpty) await selectRanking(loaded.first);
    } on Object catch (error) {
      if (generation != _rankingListGeneration) return;
      rankingsError = '榜单加载失败：$error';
    } finally {
      if (generation == _rankingListGeneration) {
        isLoadingRankings = false;
        notifyListeners();
      }
    }
  }

  Future<void> selectRanking(PlatformRanking ranking) async {
    final generation = ++_rankingTrackGeneration;
    selectedRanking = ranking;
    rankingTracks = const [];
    rankingsError = null;
    isLoadingRankingTracks = true;
    notifyListeners();
    try {
      final loaded = await onlineSearchService.loadRankingTracks(ranking);
      if (generation != _rankingTrackGeneration) return;
      rankingTracks = loaded;
      if (loaded.isEmpty) rankingsError = '该榜单暂时没有歌曲';
    } on Object catch (error) {
      if (generation != _rankingTrackGeneration) return;
      rankingsError = '榜单歌曲加载失败：$error';
    } finally {
      if (generation == _rankingTrackGeneration) {
        isLoadingRankingTracks = false;
        notifyListeners();
      }
    }
  }

  List<Track> get visibleTracks {
    final base = selectedFolder == null ? tracks : folderTracks;
    final needle = query.trim().toLowerCase();
    if (needle.isEmpty) return base;
    return base
        .where(
          (track) => '${track.title} ${track.artist} ${track.album}'
              .toLowerCase()
              .contains(needle),
        )
        .toList();
  }

  MusicFolder? get selectedFolder {
    for (final folder in folders) {
      if (folder.id == selectedFolderId) return folder;
    }
    return null;
  }

  List<Track> get folderTracks {
    final folder = selectedFolder;
    if (folder == null) return const [];
    final byId = {for (final track in tracks) track.id: track};
    return [for (final id in folder.trackIds) ?byId[id]];
  }

  Set<String> folderIdsOf(String trackId) => {
    for (final folder in folders)
      if (folder.trackIds.contains(trackId)) folder.id,
  };

  void selectFolder(String? id) {
    selectedFolderId = id;
    notifyListeners();
  }

  Future<MusicFolder?> createFolder(String name) async {
    try {
      final folder = await musicRepository.createFolder(name);
      folders = await musicRepository.loadFolders();
      message = '已创建文件夹 ${folder.name}';
      notifyListeners();
      return folder;
    } on Object catch (error) {
      message = '创建文件夹失败：$error';
      notifyListeners();
      return null;
    }
  }

  Future<void> deleteFolder(String id) async {
    try {
      await musicRepository.deleteFolder(id);
      folders = await musicRepository.loadFolders();
      if (selectedFolderId == id) selectedFolderId = null;
      message = '已删除文件夹';
    } on Object catch (error) {
      message = '删除文件夹失败：$error';
    }
    notifyListeners();
  }

  Future<void> addTrackToFolder(String folderId, String trackId) async {
    try {
      await musicRepository.addTrackToFolder(folderId, trackId);
      folders = await musicRepository.loadFolders();
      final name = selectedFolderName(folderId);
      message = '已收藏到 ${name ?? '文件夹'}';
    } on Object catch (error) {
      message = '收藏失败：$error';
    }
    notifyListeners();
  }

  Future<void> favoriteTrack(String folderId, Track track) async {
    try {
      if (!tracks.any((item) => item.id == track.id)) {
        tracks = [...tracks, track];
        await musicRepository.saveTracks(tracks);
      }
      await musicRepository.addTrackToFolder(folderId, track.id);
      folders = await musicRepository.loadFolders();
      final name = selectedFolderName(folderId);
      message = '已收藏到 ${name ?? '文件夹'}';
    } on Object catch (error) {
      message = '收藏失败：$error';
    }
    notifyListeners();
  }

  Future<void> removeTrackFromFolder(String folderId, String trackId) async {
    try {
      await musicRepository.removeTrackFromFolder(folderId, trackId);
      folders = await musicRepository.loadFolders();
      message = '已移出文件夹';
    } on Object catch (error) {
      message = '移出失败：$error';
    }
    notifyListeners();
  }

  String? selectedFolderName(String id) {
    for (final folder in folders) {
      if (folder.id == id) return folder.name;
    }
    return null;
  }

  List<Track>? _directoryQueue;
  Future<void> playDirectory(List<Track> songs, String path) async {
    final known = {for (final t in tracks) t.id: t};
    _directoryQueue = [for (final t in songs) known[t.id] ?? t];
    await playTrack(_directoryQueue!.firstWhere((t) => t.uri == path));
  }

  Future<void> playTrack(Track track) async {
    if (!(_directoryQueue?.any((t) => t.id == track.id) ?? false)) {
      _directoryQueue = null;
    }
    DiagnosticLog.record(
      '播放请求 ${track.source.name} ${playbackQuality.sourceValue}',
    );
    final generation = ++_playGeneration;
    playbackPhase = PlaybackPhase.loading;
    isPlaying = false;
    current = track;
    position = Duration.zero;
    duration = track.duration;
    message = null;
    notifyListeners();
    unawaited(_loadLyrics(track));
    unawaited(playerService.stop());

    if (track.source != TrackSource.webDav &&
        track.source != TrackSource.local &&
        sources.isNotEmpty) {
      final keys = _activeSourceKeys;
      if (keys.contains(track.source.name)) {
        if (await _resolveAndPlay(track, generation)) return;
      } else if (selectedSource != null) {
        message = '所选音源不支持 ${track.source.name} 平台，请更换音源';
      }

      for (final platform in songPlatforms.entries) {
        if (generation != _playGeneration) return;
        if (!songSourceFallback) break;
        if (platform.key == track.source.name || !keys.contains(platform.key)) {
          continue;
        }
        final previousError = message;
        message = '歌曲换源：正在搜索${platform.value.label}…';
        notifyListeners();
        Track? match;
        try {
          match = await _withPlaybackTimeout(
            onlineSearchService.matchTrackToSources(track, {platform.key}),
            _sourceResolveTimeout,
          );
        } on Object catch (error) {
          DiagnosticLog.failure('歌曲换源搜索', error);
        }
        if (generation != _playGeneration) return;
        message = previousError;
        if (!songSourceFallback) break;
        if (match == null || match.source.name != platform.key) continue;
        if (await _resolveAndPlay(match, generation)) return;
      }
    }

    if (generation != _playGeneration) return;
    if (track.uri.isNotEmpty && await _tryPlay(track, generation)) return;
    if (generation != _playGeneration) return;
    playbackPhase = PlaybackPhase.idle;
    isPlaying = false;
    message ??= track.source == TrackSource.local
        ? '本地歌曲文件不可用'
        : '该歌曲暂无可用的播放地址';
    notifyListeners();
  }

  Future<bool> _resolveAndPlay(Track track, int generation) async {
    message = '正在通过洛雪音源解析整曲...';
    notifyListeners();
    try {
      final url = await _withPlaybackTimeout(
        sourceRepository.resolveUrl(
          track,
          quality: playbackQuality.sourceValue,
          background: true,
        ),
        _sourceResolveTimeout,
      );
      if (generation != _playGeneration) return false;
      if (url.trim().isEmpty) throw StateError('音源未返回播放地址');
      return _tryPlay(
        track.copyWith(uri: url, quality: '洛雪音源 · ${playbackQuality.label}'),
        generation,
      );
    } on Object catch (error) {
      if (generation != _playGeneration) return false;
      DiagnosticLog.failure('音源解析', error);
      message = '整曲解析失败，该歌曲暂无播放地址';
      return false;
    }
  }

  Future<bool> _tryPlay(Track track, int generation) async {
    var finalTrack = track;
    try {
      if (track.source != TrackSource.webDav && _isNetworkUri(track.uri)) {
        message = '正在下载整曲，请稍候...';
        notifyListeners();
        final cachePath = await _cachePathIfReady(
          track,
          generation: generation,
        );
        if (generation != _playGeneration) return false;
        if (cachePath != null) {
          finalTrack = track.copyWith(uri: cachePath);
        } else {
          message = '音源响应较慢，已切换为直接播放';
          notifyListeners();
        }
      }
      if (generation != _playGeneration) return false;
      if (track.source == TrackSource.webDav) {
        final uri = await DavService.call(
          'play',
          id: track.sourceId!,
          path: track.uri,
        );
        if (generation != _playGeneration) return false;
        await playerService.play(track.copyWith(uri: uri));
      } else {
        await playerService.play(finalTrack);
      }
      if (generation != _playGeneration) return false;
      DiagnosticLog.record('播放器已接受播放请求');
      playbackPhase = PlaybackPhase.ready;
      isPlaying = true;
      final switched = current?.source != finalTrack.source;
      current = finalTrack;
      if (switched) unawaited(_loadLyrics(finalTrack));
      message = null;
      notifyListeners();
      return true;
    } on Object catch (error) {
      if (generation != _playGeneration) return false;
      DiagnosticLog.failure('播放', error);
      message = track.source == TrackSource.webDav
          ? '网络曲库播放失败，请检查连接和权限'
          : '播放失败：$error';
      return false;
    }
  }

  bool _isNetworkUri(String uri) {
    final scheme = Uri.tryParse(uri)?.scheme.toLowerCase();
    return scheme == 'http' || scheme == 'https';
  }

  Future<T> _withPlaybackTimeout<T>(Future<T> future, Duration timeout) {
    final completer = Completer<T>();
    late Timer timer;
    void cleanup() {
      timer.cancel();
      _playbackTimeouts.remove(timer);
    }

    timer = Timer(timeout, () {
      _playbackTimeouts.remove(timer);
      if (!completer.isCompleted) {
        completer.completeError(TimeoutException('播放准备超时', timeout));
      }
    });
    _playbackTimeouts[timer] = completer;
    future.then(
      (value) {
        cleanup();
        if (!completer.isCompleted) completer.complete(value);
      },
      onError: (Object error, StackTrace stackTrace) {
        cleanup();
        if (!completer.isCompleted) completer.completeError(error, stackTrace);
      },
    );
    return completer.future;
  }

  Future<String?> _cachePathIfReady(
    Track track, {
    required int generation,
  }) async {
    final future = downloadService.downloadToCache(
      track,
      fallbackExtension: playbackQuality.sourceValue == 'flac'
          ? '.flac'
          : '.mp3',
      onProgress: (_) {},
      shouldCancel: () => generation != _playGeneration,
    );
    var completed = false;
    String? path;
    future.then<void>(
      (value) {
        completed = true;
        path = value;
      },
      onError: (Object error, StackTrace stackTrace) {
        completed = true;
      },
    );
    await Future<void>.value();
    await Future<void>.value();
    return completed ? path : null;
  }

  Future<void> togglePlayback() async {
    if (current == null) return;
    if (playbackPhase == PlaybackPhase.loading) return;
    if (current!.uri.isEmpty) {
      message = '演示曲目没有音频地址';
      notifyListeners();
      return;
    }
    if (playbackPhase == PlaybackPhase.idle) {
      await playTrack(current!);
      return;
    }
    final shouldPlay = !isPlaying;
    await playerService.toggle();
    isPlaying = shouldPlay;
    notifyListeners();
  }

  void cyclePlaybackMode() {
    playbackMode = PlaybackMode
        .values[(playbackMode.index + 1) % PlaybackMode.values.length];
    notifyListeners();
  }

  Future<void> setPlaybackQuality(PlaybackQuality quality) async {
    if (quality == playbackQuality) return;
    playbackQuality = quality;
    message = '播放音质已切换为 ${quality.label}';
    notifyListeners();
    final track = current;
    if (track != null &&
        track.source != TrackSource.webDav &&
        track.source != TrackSource.local &&
        track.uri.isNotEmpty) {
      await playTrack(track);
    }
  }

  Future<void> downloadCurrentTrack([PlaybackQuality? quality]) async {
    final track = current;
    if (track == null) {
      message = '当前没有可下载的音频地址';
      notifyListeners();
      return;
    }
    await downloadTrack(track, quality);
  }

  Future<void> downloadTrack(Track track, [PlaybackQuality? quality]) async {
    await downloadTrackAtQuality(
      track,
      quality?.sourceValue ?? playbackQuality.sourceValue,
    );
  }

  Future<void> downloadTrackAtQuality(Track track, String quality) async {
    if (track.source == TrackSource.webDav) {
      message = "网络曲库仅支持在线播放";
      notifyListeners();
      return;
    }
    final canResolveQuality =
        track.source != TrackSource.local &&
        (track.sourceId?.isNotEmpty ?? false);
    if (track.uri.isEmpty && !canResolveQuality) {
      message = '该歌曲没有可下载的音频地址';
      notifyListeners();
      return;
    }
    if (isDownloading) return;
    isDownloading = true;
    downloadProgress = null;
    notifyListeners();
    try {
      var downloadTrack = track;
      if (canResolveQuality) {
        message = '正在解析 ${downloadQualityLabel(quality)} 下载地址...';
        notifyListeners();
        final url = await sourceRepository.resolveUrl(
          track,
          quality: quality,
          background: true,
        );
        downloadTrack = track.copyWith(
          uri: url,
          quality: '洛雪音源 · ${downloadQualityLabel(quality)}',
        );
      }
      final path = await downloadService.download(
        downloadTrack,
        fallbackExtension: _downloadExtensionForQuality(quality),
        onProgress: (progress) {
          downloadProgress = progress;
          notifyListeners();
        },
      );
      message = !canResolveQuality
          ? '已下载到 $path'
          : '${downloadQualityLabel(quality)} 已下载到 $path';
    } on Object catch (error) {
      DiagnosticLog.failure('下载', error);
      message = '下载失败：$error';
    } finally {
      isDownloading = false;
      downloadProgress = null;
      notifyListeners();
    }
  }

  String _downloadExtensionForQuality(String quality) => switch (quality) {
    'flac' || 'flac24bit' || 'hires' => '.flac',
    'ape' => '.ape',
    'wav' => '.wav',
    _ => '.mp3',
  };

  Future<void> playNext() => _advance(auto: false);

  Future<void> playPrevious() async {
    final tracks = _directoryQueue ?? this.tracks;
    if (tracks.isEmpty || current == null) return;
    final index = _currentIndex;
    if (index < 0) return;
    await playTrack(tracks[(index - 1 + tracks.length) % tracks.length]);
  }

  Future<void> _handleCompleted() async {
    if (current == null) return;
    if (playbackMode == PlaybackMode.singleLoop) {
      await _replayCurrent();
      return;
    }
    await _advance(auto: true);
  }

  Future<void> _advance({required bool auto}) async {
    final tracks = _directoryQueue ?? this.tracks;
    if (tracks.isEmpty || current == null) return;
    final index = _currentIndex;
    final Track? next;
    if (playbackMode == PlaybackMode.shuffle) {
      next = _randomTrack(index);
    } else {
      final candidate = index + 1;
      if (candidate < tracks.length) {
        next = tracks[candidate];
      } else if (playbackMode == PlaybackMode.listLoop || !auto) {
        next = tracks.first;
      } else {
        next = null;
      }
    }
    if (next == null) {
      await playerService.stop();
      playbackPhase = PlaybackPhase.idle;
      isPlaying = false;
      position = Duration.zero;
      notifyListeners();
      return;
    }
    await playTrack(next);
  }

  Track? _randomTrack(int exceptIndex) {
    final tracks = _directoryQueue ?? this.tracks;
    if (tracks.isEmpty) return null;
    if (tracks.length == 1) return tracks.first;
    final candidates = [
      for (var index = 0; index < tracks.length; index++)
        if (index != exceptIndex) tracks[index],
    ];
    if (candidates.isEmpty) return tracks.first;
    return candidates[Random().nextInt(candidates.length)];
  }

  Future<void> _replayCurrent() async {
    final track = current;
    if (track == null || track.uri.isEmpty) return;
    if (track.source == TrackSource.webDav) {
      await playTrack(track);
      return;
    }
    await playerService.seek(Duration.zero);
    await playerService.play(track);
    isPlaying = true;
    notifyListeners();
  }

  int get _currentIndex => (_directoryQueue ?? tracks).indexWhere(
    (track) => track.id == current?.id,
  );

  Future<void> seek(double value) async {
    final maximum = playbackDuration.inMilliseconds;
    if (maximum <= 0) return;
    final target = Duration(milliseconds: value.round().clamp(0, maximum));
    position = target;
    _syncLyrics(target);
    notifyListeners();
    await playerService.seek(target);
  }

  Future<void> setVolume(double value) async {
    final next = value.clamp(0.0, 1.0);
    if (next > .001) _volumeBeforeMute = next;
    volume = next;
    notifyListeners();
    await playerService.setVolume(next);
  }

  Future<void> setSongSourceFallback(bool enabled) async {
    songSourceFallback = enabled;
    notifyListeners();
    try {
      await audioEffectSettingsStore.saveSongSourceFallback(enabled);
    } on Object catch (error) {
      message = '歌曲换源设置保存失败：$error';
      notifyListeners();
    }
  }

  Future<void> setSpatialAudioEnabled(bool enabled) async {
    try {
      await playerService.setSpatialAudioEnabled(enabled);
      spatialAudioEnabled = enabled;
      await audioEffectSettingsStore.saveSpatialAudio(enabled);
      message = enabled ? '空间音效已开启' : '空间音效已关闭';
    } on Object catch (error) {
      message = '更新空间音效失败：$error';
    }
    notifyListeners();
  }

  Future<void> toggleMute() =>
      setVolume(volume <= .001 ? _volumeBeforeMute : 0);

  Future<void> setBackgroundPlayback(bool value) async {
    backgroundPlayback = value;
    notifyListeners();
    try {
      await windowLifecycleService?.setCloseToTray(value);
      message = value ? '关闭窗口后将在托盘继续播放' : '关闭窗口将退出 WCMusic';
    } on Object catch (error) {
      backgroundPlayback = !value;
      message = '更新后台播放设置失败：$error';
    }
    notifyListeners();
  }

  Future<void> setFloatingLyrics(bool value) async {
    try {
      final enabled = await floatingLyricsService.setEnabled(value);
      if (value && !enabled) {
        floatingLyricsEnabled = false;
        message = '请在系统设置中允许 WCMusic 显示悬浮窗，然后再次启用歌词';
      } else {
        floatingLyricsEnabled = value;
        message = value ? '歌词浮层已开启' : '歌词浮层已关闭';
        if (value) {
          await floatingLyricsService.setStyle(_overlayStyle);
          final track = current;
          if (track == null) {
            await floatingLyricsService.update(
              title: 'WCMusic',
              currentLine: '播放歌曲后将在这里显示歌词',
              nextLine: '',
            );
          } else {
            await _loadLyrics(track);
          }
        }
      }
    } on Object catch (error) {
      floatingLyricsEnabled = false;
      message = '开启歌词浮层失败：$error';
    }
    notifyListeners();
  }

  Future<void> _loadSpatialAudioSetting() async {
    try {
      final enabled = await audioEffectSettingsStore.loadSpatialAudio();
      if (enabled) await playerService.setSpatialAudioEnabled(true);
      spatialAudioEnabled = enabled;
      notifyListeners();
    } on Object catch (error) {
      message = '恢复空间音效设置失败：$error';
      notifyListeners();
    }
  }

  Future<void> _loadLyricsStyle() async {
    try {
      lyricsStyle = await floatingLyricsService.loadStyle();
      notifyListeners();
    } on Object {
      // 使用默认样式
    }
  }

  Future<void> updateLyricsStyle(LyricsOverlayStyle style) async {
    lyricsStyle = style;
    notifyListeners();
    try {
      await floatingLyricsService.setStyle(_overlayStyle);
      await floatingLyricsService.saveStyle(style);
      _syncLyrics(position);
    } on Object catch (error) {
      message = '更新歌词样式失败：$error';
      notifyListeners();
    }
  }

  Future<void> _loadLyrics(Track track) async {
    final generation = ++_lyricGeneration;
    lyricsStatus = '正在加载歌词…';
    lyrics = const [];
    currentLyricIndex = -1;
    await floatingLyricsService.update(
      title: '${track.title} · ${track.artist}',
      currentLine: '正在加载歌词...',
      nextLine: '',
    );
    try {
      var lyricTrack = track;
      if (track.source == TrackSource.local ||
          track.source == TrackSource.custom) {
        final matched = await onlineSearchService.matchTrackToSources(
          track,
          const {'wy'},
        );
        if (matched != null) lyricTrack = matched;
      }
      if (generation != _lyricGeneration || current?.id != track.id) return;
      final loaded = await lyricService.loadLyrics(lyricTrack);
      if (generation != _lyricGeneration || current?.id != track.id) return;
      lyrics = loaded;
      if (loaded.isEmpty) {
        lyricsStatus = '暂无歌词';
        await floatingLyricsService.update(
          title: '${track.title} · ${track.artist}',
          currentLine: '暂无歌词',
          nextLine: '',
        );
      } else {
        _syncLyrics(position);
      }
    } on Object {
      if (generation != _lyricGeneration || current?.id != track.id) return;
      lyricsStatus = '歌词暂时不可用';
      await floatingLyricsService.update(
        title: '${track.title} · ${track.artist}',
        currentLine: '歌词暂时不可用',
        nextLine: '',
      );
    }
    if (_disposed) return;
    notifyListeners();
  }

  void _syncLyrics(Duration value) {
    if (lyrics.isEmpty) {
      currentLyricIndex = -1;
      return;
    }
    var nextIndex = -1;
    for (var index = 0; index < lyrics.length; index++) {
      if (lyrics[index].time > value) break;
      nextIndex = index;
    }
    currentLyricIndex = nextIndex;
    if (!floatingLyricsEnabled) return;
    final track = current;
    if (track == null) return;
    String displayText(LyricLine line) {
      final translation = line.translation?.trim();
      return lyricsStyle.showTranslation &&
              translation != null &&
              translation.isNotEmpty
          ? translation
          : line.text;
    }

    final currentLine = nextIndex < 0
        ? track.title
        : displayText(lyrics[nextIndex]);
    final currentOriginalLine = nextIndex < 0
        ? track.title
        : lyrics[nextIndex].text;
    final currentTranslation = nextIndex < 0
        ? ''
        : lyrics[nextIndex].translation?.trim() ?? '';
    final followingIndex = nextIndex + 1;
    final nextLine = followingIndex < lyrics.length
        ? displayText(lyrics[followingIndex])
        : '';
    const radius = 5;
    final windowStart = (nextIndex - radius).clamp(0, lyrics.length - 1);
    final windowEnd = (nextIndex + radius + 1).clamp(0, lyrics.length);
    final windowLines = [
      for (var index = windowStart; index < windowEnd; index++)
        displayText(lyrics[index]),
    ];
    final lineStart = nextIndex >= 0 ? lyrics[nextIndex].time : Duration.zero;
    final lineEnd = followingIndex < lyrics.length
        ? lyrics[followingIndex].time
        : playbackDuration;
    final lineSpan = lineEnd - lineStart;
    final lineProgress = lineSpan.inMilliseconds <= 0
        ? 0.0
        : ((value - lineStart).inMilliseconds / lineSpan.inMilliseconds).clamp(
            0.0,
            1.0,
          );
    unawaited(
      floatingLyricsService.update(
        title: '${track.title} · ${track.artist}',
        currentLine: currentLine,
        nextLine: nextLine,
        currentTranslation: currentTranslation,
        currentOriginalLine: currentOriginalLine,
        lines: windowLines,
        currentIndex: nextIndex - windowStart,
        lineProgress: lineProgress,
      ),
    );
  }

  bool get canLoadMoreOnlineResults =>
      onlineResults.length >= onlineSearchPageSize;

  void setQuery(String value) {
    query = value;
    notifyListeners();
  }

  Future<void> searchOnline(String value, {int page = 1}) async {
    final keyword = value.trim();
    onlineQuery = keyword;
    onlineSearchPage = page < 1 ? 1 : page;
    final generation = ++_searchGeneration;
    if (keyword.isEmpty) {
      onlineResults = const [];
      onlineSearchError = null;
      isSearchingOnline = false;
      notifyListeners();
      return;
    }

    isSearchingOnline = true;
    onlineSearchError = null;
    notifyListeners();
    try {
      final results = await onlineSearchService.search(
        keyword,
        limit: onlineSearchPageSize,
        page: onlineSearchPage,
        channel: onlineSearchChannel,
      );
      if (generation != _searchGeneration) return;
      onlineResults = results;
    } on Object catch (error) {
      if (generation != _searchGeneration) return;
      onlineResults = const [];
      DiagnosticLog.failure('在线搜索', error);
      onlineSearchError = '搜索失败，请检查网络后重试：$error';
    } finally {
      if (generation == _searchGeneration) {
        isSearchingOnline = false;
        notifyListeners();
      }
    }
  }

  Future<void> selectOnlineSearchChannel(OnlineSearchChannel channel) async {
    if (channel == onlineSearchChannel) return;
    onlineSearchChannel = channel;
    notifyListeners();
    if (onlineQuery.isNotEmpty) await searchOnline(onlineQuery);
  }

  Future<void> importPlaylist(String path, List<int> bytes) async {
    try {
      await musicRepository.importFile(path, bytes);
      await load();
      message = '已导入歌单';
    } on FormatException catch (error) {
      message = error.message;
    } on Object catch (error) {
      message = '导入失败：$error';
    }
    notifyListeners();
  }

  Future<void> updateDav(String id, List<Track> items) async {
    final incoming = {for (final t in items) t.id: t};
    final next = <Track>[];
    for (final t in tracks) {
      if (t.source != TrackSource.webDav || t.sourceId != id) {
        next.add(t);
        continue;
      }
      final fresh = incoming.remove(t.id);
      if (fresh != null) {
        next.add(fresh.copyWith(isFavorite: t.isFavorite));
      }
    }
    tracks = [...next, ...incoming.values];
    await musicRepository.saveTracks(tracks);
    if (!_disposed) notifyListeners();
  }

  Future<void> importLocalAudio(List<String> paths) async {
    if (paths.isEmpty) return;
    try {
      final imported = await musicRepository.importAudioFiles(paths);
      tracks = await musicRepository.loadTracks();
      message = '已复制并添加 ${imported.length} 首本地音乐';
    } on Object catch (error) {
      message = '导入本地音乐失败：$error';
    }
    notifyListeners();
  }

  Future<void> reorderTracks(int oldIndex, int newIndex) async {
    final reordered = [...tracks];
    final track = reordered.removeAt(oldIndex);
    reordered.insert(newIndex, track);
    tracks = reordered;
    await musicRepository.saveTracks(tracks);
    notifyListeners();
  }

  Future<void> importSource(String rawScript) async {
    try {
      final source = await sourceRepository.importScript(rawScript);
      sources = await sourceRepository.loadSources();
      message = '已启用 ${source.name}';
    } on FormatException catch (error) {
      message = error.message;
    } on Object catch (error) {
      message = '导入失败：$error';
    }
    notifyListeners();
  }

  Future<SourceImportResult> importSources(
    List<({String name, String script})> entries,
  ) async {
    if (isImportingSources) {
      return const SourceImportResult(imported: 0, failures: []);
    }
    isImportingSources = true;
    var imported = 0;
    final failures = <String>[];
    notifyListeners();
    try {
      for (final entry in entries) {
        try {
          await sourceRepository.importScript(entry.script);
          imported++;
        } on FormatException catch (error) {
          failures.add('${entry.name}：${error.message}');
        } on Object catch (error) {
          failures.add('${entry.name}：$error');
        }
      }
      sources = await sourceRepository.loadSources();
      message = imported > 0 ? '已导入 $imported 个音源' : '没有可导入的音源';
    } finally {
      isImportingSources = false;
      notifyListeners();
    }
    return SourceImportResult(imported: imported, failures: failures);
  }

  Future<void> selectSource(String? id) async {
    String? name;
    if (id != null) {
      for (final source in sources) {
        if (source.id == id) {
          name = source.name;
          break;
        }
      }
    }
    try {
      await sourceRepository.selectSource(id);
      selectedSourceId = id;
      message = id == null ? '已恢复自动选择所有音源' : '已选择 $name 用于整曲解析';
    } on Object catch (error) {
      message = '选择音源失败：$error';
    }
    notifyListeners();
  }

  Future<void> deleteSource(String id) async {
    try {
      await sourceRepository.deleteSource(id);
      sources = await sourceRepository.loadSources();
      selectedSourceId = await sourceRepository.loadSelectedSourceId();
      message = '已删除音源';
    } on Object catch (error) {
      message = '删除失败：$error';
    }
    notifyListeners();
  }

  @override
  void dispose() {
    _fontsDisposed = true;
    _disposed = true;
    _playGeneration++;
    for (final entry in _playbackTimeouts.entries.toList()) {
      entry.key.cancel();
      if (!entry.value.isCompleted) {
        entry.value.completeError(StateError('播放器已关闭'));
      }
    }
    _playbackTimeouts.clear();
    _lyricGeneration++;
    unawaited(_playingSubscription?.cancel());
    unawaited(_positionSubscription?.cancel());
    unawaited(_durationSubscription?.cancel());
    unawaited(_volumeSubscription?.cancel());
    unawaited(_completedSubscription?.cancel());
    unawaited(_errorSubscription?.cancel());
    floatingLyricsService.setLockChangedCallback(null);
    unawaited(playerService.dispose());
    unawaited(floatingLyricsService.dispose());
    super.dispose();
  }
}
