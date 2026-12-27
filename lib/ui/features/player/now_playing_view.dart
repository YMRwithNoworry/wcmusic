import 'dart:math' as math;
import 'dart:ui';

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
            const VolumeControl(showLabel: false),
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
        curve: Curves.easeOutCubic,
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
                  onPressed: () => setState(() => _followPlayback = true),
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
    required this.onTap,
  });

  final LyricLine line;
  final bool active;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final translation = line.translation?.trim();
    const style = TextStyle(
      fontSize: 23,
      height: 1.35,
      fontWeight: FontWeight.w700,
      color: Colors.white,
    );
    return InkWell(
      onTap: onTap,
      child: Padding(
        padding: const EdgeInsets.symmetric(vertical: 10),
        child: AnimatedOpacity(
          opacity: active ? 1 : .42,
          duration: const Duration(milliseconds: 300),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              if (active)
                _KaraokeText(text: line.text, style: style)
              else
                Text(line.text, style: style),
              if (translation != null && translation.isNotEmpty)
                Text(
                  translation,
                  style: const TextStyle(
                    fontSize: 15,
                    height: 1.45,
                    color: Colors.white70,
                  ),
                ),
            ],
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
      final start = model.lyrics[index].time;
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
    with SingleTickerProviderStateMixin {
  late final AnimationController _controller = AnimationController(
    vsync: this,
    duration: const Duration(seconds: 24),
  );

  late final Animation<double> _flowAnimation = CurvedAnimation(
    parent: _controller,
    curve: Curves.easeInOutSine,
  );

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (MediaQuery.disableAnimationsOf(context)) {
      _controller.stop();
      _controller.value = .5;
    } else if (!_controller.isAnimating) {
      _controller.repeat(reverse: true);
    }
  }

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return ClipRect(
      child: AnimatedBuilder(
        animation: _flowAnimation,
        builder: (context, child) {
          final phase = _flowAnimation.value;
          return Transform.translate(
            offset: Offset(-24 + phase * 48, 16 - phase * 32),
            child: Transform.scale(
              scale: 1.35 + phase * .10,
              child: ImageFiltered(
                imageFilter: ImageFilter.blur(
                  sigmaX: 64 + phase * 8,
                  sigmaY: 64 + phase * 8,
                ),
                child: child,
              ),
            ),
          );
        },
        child: SizedBox.expand(
          child:
              widget.track.artworkUri == null ||
                  widget.track.artworkUri!.isEmpty
              ? OrganicArtwork(
                  seed: widget.track.id,
                  size: double.infinity,
                  playing: true,
                )
              : RemoteArtwork(
                  url: widget.track.artworkUri!,
                  seed: widget.track.id,
                ),
        ),
      ),
    );
  }
}
