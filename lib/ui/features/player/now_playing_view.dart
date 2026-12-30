import 'dart:async';
import 'dart:io' show Platform;
import 'dart:ui' as ui;
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:provider/provider.dart';

import '../../../domain/models/lyric_line.dart';
import '../../../domain/models/track.dart';
import '../../core/organic_artwork.dart';
import '../../core/remote_artwork.dart';
import 'playback_mode_button.dart';
import 'playback_controls.dart';
import 'player_view_model.dart';

class NowPlayingView extends StatelessWidget {
  const NowPlayingView({super.key});

  @override
  Widget build(BuildContext context) {
    final track = context.select((PlayerViewModel model) => model.current);
    if (track == null) return const SizedBox.shrink();
    final baseTheme = Theme.of(context);
    final focusedTheme = baseTheme.copyWith(
      brightness: Brightness.dark,
      iconTheme: const IconThemeData(color: Colors.white),
      sliderTheme: baseTheme.sliderTheme.copyWith(
        activeTrackColor: Colors.white,
        inactiveTrackColor: Colors.white24,
        thumbColor: Colors.white,
      ),
      colorScheme: ColorScheme.fromSeed(
        seedColor: baseTheme.colorScheme.primary,
        brightness: Brightness.dark,
      ),
      textTheme: baseTheme.textTheme.apply(
        bodyColor: Colors.white,
        displayColor: Colors.white,
      ),
    );

    return Theme(
      data: focusedTheme,
      child: Scaffold(
        backgroundColor: Colors.black,
        body: Stack(
          children: [
            Positioned.fill(
              child: AnimatedSwitcher(
                key: const ValueKey("amll-backdrop"),
                duration: const Duration(milliseconds: 900),
                child: _DynamicArtworkBackdrop(
                  key: ValueKey(track.id),
                  track: track,
                ),
              ),
            ),
            Positioned.fill(
              child: ColoredBox(color: Colors.black.withValues(alpha: .5)),
            ),
            SafeArea(child: _FocusedPlayer(track: track)),
          ],
        ),
      ),
    );
  }
}

class _FocusedPlayer extends StatelessWidget {
  const _FocusedPlayer({required this.track});

  final Track track;

  @override
  Widget build(BuildContext context) {
    final playing = context.select((PlayerViewModel model) => model.isPlaying);
    final model = context.read<PlayerViewModel>();
    return LayoutBuilder(
      builder: (context, constraints) {
        final wide =
            constraints.maxWidth >= 760 ||
            (constraints.maxWidth >= 580 && constraints.maxHeight < 480);
        final header = Row(
          children: [
            IconButton(
              onPressed: () => Navigator.pop(context),
              icon: const Icon(LucideIcons.chevronDown),
              tooltip: '关闭聚焦播放',
            ),
            Expanded(
              child: Column(
                mainAxisSize: MainAxisSize.min,
                children: [
                  Text(
                    track.title,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: const TextStyle(
                      fontSize: 18,
                      fontWeight: FontWeight.bold,
                    ),
                  ),
                  Text(
                    [
                      track.artist,
                      track.album,
                    ].where((s) => s.isNotEmpty).join(' · '),
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: const TextStyle(fontSize: 13, color: Colors.white70),
                  ),
                ],
              ),
            ),
            const DownloadButton(),
          ],
        );
        final artwork = LayoutBuilder(
          builder: (context, box) {
            final size = math.min(box.maxWidth * .74, box.maxHeight);
            return Center(
              child: Hero(
                tag: 'art-${track.id}',
                child: SizedBox.square(
                  dimension: size,
                  child: DecoratedBox(
                    decoration: BoxDecoration(
                      borderRadius: BorderRadius.circular(22),
                      boxShadow: const [
                        BoxShadow(
                          color: Colors.black38,
                          blurRadius: 24,
                          offset: Offset(0, 10),
                        ),
                      ],
                    ),
                    child: ClipRRect(
                      borderRadius: BorderRadius.circular(22),
                      child: track.artworkUri?.isNotEmpty == true
                          ? RemoteArtwork(
                              url: track.artworkUri!,
                              seed: track.id,
                            )
                          : OrganicArtwork(
                              seed: track.id,
                              size: size,
                              playing: playing,
                            ),
                    ),
                  ),
                ),
              ),
            );
          },
        );
        final lyrics = _LyricsPanel(key: ValueKey(track.id));
        final controls = Column(
          children: [
            header,
            const SizedBox(height: 8),
            Expanded(flex: wide ? 1 : 5, child: artwork),
            if (!wide) Expanded(flex: 6, child: lyrics),
            PlaybackProgress(compact: constraints.maxHeight < 600),
            Row(
              mainAxisAlignment: MainAxisAlignment.spaceEvenly,
              children: [
                const PlaybackModeButton(),
                IconButton(
                  onPressed: model.playPrevious,
                  icon: const Icon(LucideIcons.skipBack),
                  tooltip: '上一首',
                ),
                IconButton.filled(
                  iconSize: 32,
                  onPressed: model.togglePlayback,
                  icon: Icon(playing ? LucideIcons.pause : LucideIcons.play),
                  tooltip: playing ? '暂停' : '播放',
                ),
                IconButton(
                  onPressed: model.playNext,
                  icon: const Icon(LucideIcons.skipForward),
                  tooltip: '下一首',
                ),
                const FloatingLyricsButton(),
              ],
            ),
            VolumeControl(showLabel: false, showMixer: Platform.isAndroid),
          ],
        );
        return Padding(
          padding: const EdgeInsets.symmetric(horizontal: 12),
          child: wide
              ? Row(
                  children: [
                    SizedBox(
                      width: math.min(500, constraints.maxWidth * .46),
                      child: controls,
                    ),
                    Expanded(child: lyrics),
                  ],
                )
              : controls,
        );
      },
    );
  }
}

class _LyricsPanel extends StatefulWidget {
  const _LyricsPanel({super.key});

  @override
  State<_LyricsPanel> createState() => _LyricsPanelState();
}

class _LyricsPanelState extends State<_LyricsPanel> {
  bool _followPlayback = true;
  Timer? _resume;
  @override
  void dispose() {
    _resume?.cancel();
    super.dispose();
  }

  void _follow(GlobalKey key) {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      final anchor = key.currentContext;
      if (!mounted || anchor == null || !_followPlayback) return;
      final viewport = Scrollable.of(anchor).position.viewportDimension;
      Scrollable.ensureVisible(
        anchor,
        alignment: anchor.size!.height > viewport ? 0 : .38,
        duration: MediaQuery.disableAnimationsOf(anchor)
            ? Duration.zero
            : const Duration(milliseconds: 460),
        curve: Curves.easeOutBack,
      );
    });
  }

  @override
  Widget build(BuildContext context) {
    final lines = context.select((PlayerViewModel model) => model.lyrics);
    final current = context.select(
      (PlayerViewModel model) => model.currentLyricIndex,
    );
    if (lines.isEmpty) {
      final status = context.select(
        (PlayerViewModel model) => model.lyricsStatus,
      );
      return Center(
        child: Text(status, style: const TextStyle(color: Colors.white70)),
      );
    }
    return LayoutBuilder(
      builder: (context, constraints) {
        if (_followPlayback) {
          _follow(GlobalObjectKey(lines[math.max(0, current)]));
        }
        return Stack(
          children: [
            NotificationListener<UserScrollNotification>(
              onNotification: (notification) {
                _resume?.cancel();
                if (notification.direction == ScrollDirection.idle) {
                  _resume = Timer(const Duration(seconds: 3), () {
                    if (mounted) setState(() => _followPlayback = true);
                  });
                }
                if (_followPlayback &&
                    notification.direction != ScrollDirection.idle) {
                  setState(() => _followPlayback = false);
                }
                return false;
              },
              child: ShaderMask(
                blendMode: BlendMode.dstIn,
                shaderCallback: (bounds) => const LinearGradient(
                  begin: Alignment.topCenter,
                  end: Alignment.bottomCenter,
                  colors: [
                    Colors.transparent,
                    Colors.white,
                    Colors.white,
                    Colors.transparent,
                  ],
                  stops: [0, .08, .9, 1],
                ).createShader(bounds),
                child: SingleChildScrollView(
                  primary: false,
                  padding: EdgeInsets.fromLTRB(
                    12,
                    constraints.maxHeight * .18,
                    12,
                    constraints.maxHeight * .62,
                  ),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      for (var i = 0; i < lines.length; i++)
                        _LyricRow(
                          key: GlobalObjectKey(lines[i]),
                          line: lines[i],
                          active: current == i,
                          distance: (current - i).abs(),
                          onTap: () {
                            setState(() => _followPlayback = true);
                            context.read<PlayerViewModel>().seek(
                              lines[i].time.inMilliseconds.toDouble(),
                            );
                          },
                        ),
                    ],
                  ),
                ),
              ),
            ),
            if (!_followPlayback)
              Positioned(
                right: 8,
                bottom: 8,
                child: IconButton.filledTonal(
                  onPressed: () {
                    _resume?.cancel();
                    setState(() => _followPlayback = true);
                  },
                  tooltip: '跟随播放进度',
                  icon: const Icon(LucideIcons.locateFixed),
                ),
              ),
          ],
        );
      },
    );
  }
}

class _LyricRow extends StatelessWidget {
  const _LyricRow({
    super.key,
    required this.line,
    required this.active,
    required this.distance,
    required this.onTap,
  });

  final LyricLine line;
  final bool active;
  final int distance;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final translation = line.translation?.trim();
    final family = context.select(
      (PlayerViewModel m) =>
          m.lyricsFont ?? (m.appFont == null ? null : 'Segoe UI'),
    );
    final style = TextStyle(
      fontFamily: family,
      fontSize: 23,
      height: 1.35,
      fontWeight: FontWeight.w700,
      color: Colors.white,
    );
    final a = context.select((PlayerViewModel m) => m.amll);
    final animate = a.motion && !MediaQuery.disableAnimationsOf(context);
    final sigma = a.blur && !active ? math.min(distance * .55, 2.4) : 0.0;
    return AnimatedScale(
      scale: animate && !active ? 0.9 : 1.0,
      alignment: Alignment.centerLeft,
      curve: Curves.easeOutBack,
      duration: Duration(
        milliseconds: animate ? 320 + math.min(distance, 5) * 32 : 0,
      ),
      child: ImageFiltered(
        enabled: sigma > 0,
        imageFilter: ui.ImageFilter.blur(sigmaX: sigma, sigmaY: sigma),
        child: InkWell(
          onTap: onTap,
          child: Padding(
            padding: const EdgeInsets.symmetric(vertical: 10),
            child: AnimatedOpacity(
              opacity: active ? 1 : .42,
              duration: const Duration(milliseconds: 300),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  if (active && a.motion)
                    _KaraokeText(text: line.text, style: style)
                  else
                    Text(line.text, style: style),
                  if (translation != null && translation.isNotEmpty)
                    Text(
                      translation,
                      style: TextStyle(
                        fontFamily: family,
                        fontSize: 15,
                        height: 1.45,
                        color: Colors.white70,
                      ),
                    ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}

class _KaraokeText extends StatelessWidget {
  const _KaraokeText({required this.text, required this.style});

  final String text;
  final TextStyle style;

  @override
  Widget build(BuildContext context) {
    final progress = context.select((PlayerViewModel model) {
      final index = model.currentLyricIndex;
      if (index < 0) return 0.0;
      final line = model.lyrics[index];
      if (line.words.isNotEmpty) return line.progress(model.position);
      final start = line.time;
      final end = index + 1 < model.lyrics.length
          ? model.lyrics[index + 1].time
          : model.playbackDuration;
      final span = (end - start).inMilliseconds;
      if (span <= 0) return 1.0;
      return ((model.position - start).inMilliseconds / span).clamp(0.0, 1.0);
    });
    // 普通 LRC 只有行时间。按字素分配时长，让折行文字也按阅读顺序点亮。
    final characters = text.characters.toList();
    return TweenAnimationBuilder<double>(
      key: ValueKey(text),
      tween: Tween(begin: progress, end: progress),
      duration: const Duration(milliseconds: 100),
      builder: (context, value, child) {
        final cursor = value * characters.length;
        return Text.rich(
          TextSpan(
            children: [
              for (var i = 0; i < characters.length; i++)
                TextSpan(
                  text: characters[i],
                  style: TextStyle(
                    color: Color.lerp(
                      Colors.white54,
                      Colors.white,
                      (cursor - i).clamp(0.0, 1.0),
                    ),
                  ),
                ),
            ],
          ),
          style: style,
        );
      },
    );
  }
}

class _DynamicArtworkBackdrop extends StatefulWidget {
  const _DynamicArtworkBackdrop({super.key, required this.track});

  final Track track;

  @override
  State<_DynamicArtworkBackdrop> createState() =>
      _DynamicArtworkBackdropState();
}

class _DynamicArtworkBackdropState extends State<_DynamicArtworkBackdrop>
    with SingleTickerProviderStateMixin, WidgetsBindingObserver {
  static final _cache = <String, List<double>>{};
  static final _program = ui.FragmentProgram.fromAsset('shaders/flow.frag');
  static const fallback = [
    .21,
    .31,
    .56,
    .58,
    .25,
    .49,
    .12,
    .47,
    .48,
    .28,
    .17,
    .39,
  ];
  late final AnimationController clock;
  final phase = ValueNotifier(0.0);
  bool playing = false, staticMode = false, foreground = true;
  int interval = 16666, last = 0;
  double velocity = 0, speed = 1;
  ui.FragmentShader? shader;
  List<double> colors = fallback;
  @override
  void initState() {
    super.initState();
    clock = AnimationController(vsync: this, duration: const Duration(days: 1))
      ..addListener(tick);
    WidgetsBinding.instance.addObserver(this);
    load();
  }

  Future<void> load() async {
    try {
      final program = await _program;
      if (!mounted) return;
      setState(() => shader = program.fragmentShader());
      final url = widget.track.artworkUri;
      if (url == null || url.isEmpty) return;
      if (!_cache.containsKey(url)) {
        final data = await ArtworkLoader().load(url);
        final codec = await ui.instantiateImageCodec(
          data,
          targetWidth: 2,
          targetHeight: 2,
        );
        final frame = await codec.getNextFrame();
        codec.dispose();
        final bytes = await frame.image.toByteData();
        frame.image.dispose();
        if (bytes == null) return;
        if (_cache.length >= 40) _cache.remove(_cache.keys.first);
        _cache[url] = [
          for (int i = 0; i < 16; i++)
            if (i % 4 != 3) bytes.getUint8(i) / 255,
        ];
      }
      if (mounted) setState(() => colors = _cache[url]!);
    } catch (_) {
      /* 无封面或设备不支持着色器时保留主题配色。 */
    }
  }

  void tick() {
    final now = clock.lastElapsedDuration?.inMicroseconds ?? 0;
    final elapsed = now - last;
    if (elapsed < interval) return;
    last = now;
    final dt = math.min(elapsed / 1e6, .1);
    velocity += ((playing ? 1 : 0) - velocity) * math.min(1, dt * 4);
    phase.value += dt * speed * velocity * .36;
    if (!playing && velocity < .01) clock.stop();
  }

  void sync() {
    if (!foreground || staticMode) {
      clock.stop();
      return;
    }
    if (playing && !clock.isAnimating) {
      last = 0;
      clock.repeat();
    }
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    foreground = state == AppLifecycleState.resumed;
    sync();
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    clock.dispose();
    phase.dispose();
    shader?.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final a = context.select((PlayerViewModel m) => m.amll);
    playing = context.select((PlayerViewModel m) => m.isPlaying);
    speed = a.speed;
    interval = a.quality == 2 ? 32000 : 15500;
    staticMode =
        !a.flow ||
        a.quality == 3 ||
        MediaQuery.disableAnimationsOf(context) ||
        !TickerMode.valuesOf(context).enabled;
    sync();
    if (!a.flow) return const ColoredBox(color: Color(0xff242435));
    if (shader == null) {
      return const DecoratedBox(
        decoration: BoxDecoration(
          gradient: LinearGradient(
            colors: [Color(0xff3b457c), Color(0xff692e61)],
          ),
        ),
      );
    }
    return RepaintBoundary(
      child: CustomPaint(
        painter: _FlowPainter(shader!, colors, phase),
        size: Size.infinite,
      ),
    );
  }
}

class _FlowPainter extends CustomPainter {
  _FlowPainter(this.shader, this.colors, this.phase) : super(repaint: phase);
  final ui.FragmentShader shader;
  final List<double> colors;
  final ValueNotifier<double> phase;
  @override
  void paint(Canvas canvas, Size size) {
    final values = [size.width, size.height, phase.value, ...colors];
    for (int i = 0; i < values.length; i++) {
      shader.setFloat(i, values[i]);
    }
    canvas.drawRect(Offset.zero & size, Paint()..shader = shader);
  }

  @override
  bool shouldRepaint(_FlowPainter old) =>
      old.colors != colors || old.shader != shader;
}
