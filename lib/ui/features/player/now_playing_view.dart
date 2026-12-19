import 'dart:math' as math;
import 'dart:ui';

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:provider/provider.dart';

import '../../../domain/models/lyric_line.dart';
import '../../../domain/models/track.dart';
import '../../core/breathing_widget.dart';
import '../../core/organic_artwork.dart';
import '../../core/remote_artwork.dart';
import 'playback_mode_button.dart';
import 'playback_controls.dart';
import 'player_view_model.dart';

class NowPlayingView extends StatelessWidget {
  const NowPlayingView({super.key});

  @override
  Widget build(BuildContext context) {
    final viewModel = context.watch<PlayerViewModel>();
    final track = viewModel.current;
    if (track == null) return const SizedBox.shrink();
    final baseTheme = Theme.of(context);
    final focusedTheme = baseTheme.copyWith(
      brightness: Brightness.dark,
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
              child: ColoredBox(color: Colors.black.withValues(alpha: .34)),
            ),
            SafeArea(
              child: Stack(
                children: [
                  Positioned(
                    left: 12,
                    top: 10,
                    child: IconButton.filledTonal(
                      onPressed: () => Navigator.pop(context),
                      icon: const Icon(LucideIcons.x),
                      tooltip: '关闭聚焦播放',
                    ),
                  ),
                  Positioned.fill(child: _FocusedPlayer(track: track)),
                ],
              ),
            ),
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
    final viewModel = context.watch<PlayerViewModel>();
    return LayoutBuilder(
      builder: (context, constraints) {
        final widthBound = (constraints.maxWidth - 48).clamp(220.0, 560.0);
        final heightBound = (constraints.maxHeight - 300).clamp(200.0, 560.0);
        final artworkSize = math.min(widthBound, heightBound);
        final artworkAndControls = SingleChildScrollView(
          padding: const EdgeInsets.fromLTRB(24, 18, 12, 24),
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 560),
            child: Column(
              children: [
                BreathingWidget(
                  enabled: viewModel.isPlaying,
                  duration: const Duration(seconds: 5),
                  scaleAmplitude: 0.015,
                  opacityAmplitude: 0.03,
                  child: Hero(
                    tag: 'art-${track.id}',
                    child: DecoratedBox(
                      decoration: BoxDecoration(
                        borderRadius: BorderRadius.circular(8),
                        boxShadow: [
                          BoxShadow(
                            color: Colors.black.withValues(alpha: .36),
                            blurRadius: 42,
                            offset: const Offset(0, 20),
                          ),
                        ],
                      ),
                      child:
                          track.artworkUri == null || track.artworkUri!.isEmpty
                          ? OrganicArtwork(
                              seed: track.id,
                              size: artworkSize,
                              playing: viewModel.isPlaying,
                            )
                          : RemoteArtwork(
                              url: track.artworkUri!,
                              seed: track.id,
                            ),
                    ),
                  ),
                ),
                const SizedBox(height: 22),
                Text(
                  track.title,
                  textAlign: TextAlign.center,
                  maxLines: 2,
                  overflow: TextOverflow.ellipsis,
                  style: Theme.of(context).textTheme.headlineMedium?.copyWith(
                    fontWeight: FontWeight.w700,
                  ),
                ),
                const SizedBox(height: 6),
                Text(
                  '${track.artist} · ${track.album}',
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: Theme.of(context).textTheme.titleMedium?.copyWith(
                    color: Colors.white.withValues(alpha: .76),
                  ),
                ),
                const SizedBox(height: 18),
                const PlaybackProgress(),
                const SizedBox(height: 8),
                _PlaybackActions(viewModel: viewModel),
                const SizedBox(height: 8),
                const SizedBox(width: 320, child: VolumeControl()),
              ],
            ),
          ),
        );
        if (constraints.maxWidth < 760) {
          return Column(
            children: [
              SizedBox(
                height: constraints.maxHeight * .54,
                child: artworkAndControls,
              ),
              const Expanded(child: _LyricsPanel()),
            ],
          );
        }
        return Row(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            SizedBox(
              width: math.min(500, constraints.maxWidth * .47),
              child: artworkAndControls,
            ),
            const SizedBox(width: 12),
            const Expanded(child: _LyricsPanel()),
          ],
        );
      },
    );
  }
}

class _PlaybackActions extends StatelessWidget {
  const _PlaybackActions({required this.viewModel});

  final PlayerViewModel viewModel;

  @override
  Widget build(BuildContext context) {
    return Row(
      mainAxisAlignment: MainAxisAlignment.center,
      children: [
        const PlaybackModeButton(),
        const SizedBox(width: 8),
        SpringButton(
          onTap: viewModel.playPrevious,
          child: IconButton(
            onPressed: null,
            icon: const Icon(LucideIcons.skipBack, size: 30),
            tooltip: '上一首',
          ),
        ),
        const SizedBox(width: 8),
        BreathingWidget(
          enabled: viewModel.isPlaying,
          scaleAmplitude: .08,
          child: SpringButton(
            onTap: viewModel.togglePlayback,
            child: IconButton.filled(
              iconSize: 32,
              onPressed: null,
              icon: Icon(
                viewModel.isPlaying ? LucideIcons.pause : LucideIcons.play,
              ),
              tooltip: viewModel.isPlaying ? '暂停' : '播放',
            ),
          ),
        ),
        const SizedBox(width: 8),
        SpringButton(
          onTap: viewModel.playNext,
          child: IconButton(
            onPressed: null,
            icon: const Icon(LucideIcons.skipForward, size: 30),
            tooltip: '下一首',
          ),
        ),
        const SizedBox(width: 8),
        const FloatingLyricsButton(),
        const DownloadButton(),
      ],
    );
  }
}

class _LyricsPanel extends StatefulWidget {
  const _LyricsPanel();

  @override
  State<_LyricsPanel> createState() => _LyricsPanelState();
}

class _LyricsPanelState extends State<_LyricsPanel> {
  final ScrollController _controller = ScrollController();
  bool _followPlayback = true;
  int _lastIndex = -1;

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  void _follow(int index) {
    if (!_followPlayback || index < 0 || index == _lastIndex) return;
    _lastIndex = index;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || !_controller.hasClients) return;
      final target =
          (index * 66.0 - _controller.position.viewportDimension * .42).clamp(
            0.0,
            _controller.position.maxScrollExtent,
          );
      _controller.animateTo(
        target,
        duration: const Duration(milliseconds: 420),
        curve: Curves.easeOutCubic,
      );
    });
  }

  @override
  Widget build(BuildContext context) {
    final viewModel = context.watch<PlayerViewModel>();
    final lines = viewModel.lyrics;
    _follow(viewModel.currentLyricIndex);
    if (lines.isEmpty) {
      return Center(
        child: Text(
          viewModel.message?.contains('歌词') ?? false
              ? viewModel.message!
              : '正在加载歌词…',
          style: Theme.of(context).textTheme.titleMedium?.copyWith(
            color: Colors.white.withValues(alpha: .64),
          ),
        ),
      );
    }
    return NotificationListener<UserScrollNotification>(
      onNotification: (notification) {
        if (notification.direction != ScrollDirection.idle) {
          _followPlayback = false;
        }
        return false;
      },
      child: DecoratedBox(
        decoration: BoxDecoration(
          color: Colors.black.withValues(alpha: .18),
          borderRadius: BorderRadius.circular(18),
          border: Border.all(color: Colors.white.withValues(alpha: .08)),
        ),
        child: Stack(
          children: [
            ListView.builder(
              controller: _controller,
              padding: const EdgeInsets.fromLTRB(18, 24, 18, 100),
              itemCount: lines.length,
              itemBuilder: (context, index) => _LyricRow(
                line: lines[index],
                active: index == viewModel.currentLyricIndex,
                progress: _lineProgress(viewModel, index),
                onTap: () =>
                    viewModel.seek(lines[index].time.inMilliseconds.toDouble()),
              ),
            ),
            if (!_followPlayback)
              Positioned(
                right: 14,
                bottom: 14,
                child: FloatingActionButton.small(
                  onPressed: () {
                    setState(() => _followPlayback = true);
                    _lastIndex = -1;
                    _follow(viewModel.currentLyricIndex);
                  },
                  tooltip: '跟随播放进度',
                  child: const Icon(LucideIcons.locateFixed),
                ),
              ),
          ],
        ),
      ),
    );
  }

  double _lineProgress(PlayerViewModel viewModel, int index) {
    if (index != viewModel.currentLyricIndex) {
      return index < viewModel.currentLyricIndex ? 1 : 0;
    }
    final line = viewModel.lyrics[index];
    final next = index + 1 < viewModel.lyrics.length
        ? viewModel.lyrics[index + 1].time
        : viewModel.playbackDuration;
    final span = next - line.time;
    if (span.inMilliseconds <= 0) return 1;
    return ((viewModel.position - line.time).inMilliseconds /
            span.inMilliseconds)
        .clamp(0.0, 1.0);
  }
}

class _LyricRow extends StatelessWidget {
  const _LyricRow({
    required this.line,
    required this.active,
    required this.progress,
    required this.onTap,
  });

  final LyricLine line;
  final bool active;
  final double progress;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final primary = Theme.of(context).colorScheme.primary;
    final style = Theme.of(context).textTheme.titleMedium?.copyWith(
      height: 1.35,
      fontWeight: active ? FontWeight.w700 : FontWeight.w500,
      color: Colors.white.withValues(alpha: active ? .94 : .48),
    );
    final translation = line.translation?.trim();
    return InkWell(
      onTap: onTap,
      borderRadius: BorderRadius.circular(10),
      child: Padding(
        padding: const EdgeInsets.symmetric(vertical: 10, horizontal: 8),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            _KaraokeText(
              text: line.text,
              style: style,
              color: primary,
              progress: active ? progress : (progress > 0 ? 1 : 0),
            ),
            if (translation != null && translation.isNotEmpty) ...[
              const SizedBox(height: 3),
              Text(
                translation,
                style: Theme.of(context).textTheme.bodySmall?.copyWith(
                  height: 1.3,
                  color: Colors.white.withValues(alpha: active ? .62 : .34),
                ),
              ),
            ],
          ],
        ),
      ),
    );
  }
}

class _KaraokeText extends StatelessWidget {
  const _KaraokeText({
    required this.text,
    required this.style,
    required this.color,
    required this.progress,
  });

  final String text;
  final TextStyle? style;
  final Color color;
  final double progress;

  @override
  Widget build(BuildContext context) {
    final value = progress.clamp(0.0, 1.0);
    if (value <= 0 || value >= 1) {
      return Text(
        text,
        style: style?.copyWith(color: value >= 1 ? color : style?.color),
      );
    }
    return ShaderMask(
      blendMode: BlendMode.srcIn,
      shaderCallback: (bounds) => LinearGradient(
        colors: [color, color, style?.color ?? Colors.white],
        stops: [0, value, (value + .012).clamp(0.0, 1.0)],
      ).createShader(bounds),
      child: Text(text, style: style?.copyWith(color: Colors.white)),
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
