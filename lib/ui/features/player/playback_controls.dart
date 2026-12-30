import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:provider/provider.dart';

import '../../../domain/models/playback_quality.dart';
import '../../../domain/models/track.dart';
import 'player_view_model.dart';
import 'mix_sheet.dart';

class PlaybackProgress extends StatelessWidget {
  const PlaybackProgress({
    super.key,
    this.showTimes = true,
    this.compact = false,
  });

  final bool showTimes;
  final bool compact;

  @override
  Widget build(BuildContext context) {
    final viewModel = context.watch<PlayerViewModel>();
    final duration = viewModel.playbackDuration;
    final maximum = duration.inMilliseconds;
    final position = viewModel.position.inMilliseconds
        .clamp(0, maximum <= 0 ? 1 : maximum)
        .toDouble();
    final slider = SliderTheme(
      data: SliderTheme.of(context).copyWith(
        trackHeight: compact ? 2 : 4,
        thumbShape: RoundSliderThumbShape(enabledThumbRadius: compact ? 5 : 7),
        overlayShape: RoundSliderOverlayShape(overlayRadius: compact ? 12 : 16),
      ),
      child: Slider(
        value: position,
        max: maximum <= 0 ? 1 : maximum.toDouble(),
        onChanged: maximum <= 0 ? null : viewModel.seek,
      ),
    );
    if (!showTimes) return slider;
    return Column(
      children: [
        slider,
        Padding(
          padding: const EdgeInsets.symmetric(horizontal: 4),
          child: Row(
            mainAxisAlignment: MainAxisAlignment.spaceBetween,
            children: [Text(_time(viewModel.position)), Text(_time(duration))],
          ),
        ),
      ],
    );
  }

  String _time(Duration value) {
    final safe = value.isNegative ? Duration.zero : value;
    return '${safe.inMinutes}:${(safe.inSeconds % 60).toString().padLeft(2, '0')}';
  }
}

class VolumeControl extends StatelessWidget {
  const VolumeControl({
    super.key,
    this.showLabel = true,
    this.showMixer = false,
  });

  final bool showLabel;
  final bool showMixer;

  @override
  Widget build(BuildContext context) {
    final viewModel = context.watch<PlayerViewModel>();
    return Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        IconButton(
          onPressed: viewModel.toggleMute,
          icon: Icon(_icon(viewModel.volume)),
          tooltip: viewModel.volume <= .001 ? '取消静音' : '静音',
        ),
        Expanded(
          child: Slider(
            value: viewModel.volume,
            onChanged: viewModel.setVolume,
          ),
        ),
        if (showMixer)
          IconButton(
            tooltip: '多轨音效',
            onPressed: () => showMixSheet(context),
            icon: Icon(
              Icons.tune,
              color: viewModel.mix.enabled
                  ? Theme.of(context).colorScheme.primary
                  : null,
            ),
          ),
        if (showLabel)
          SizedBox(
            width: 42,
            child: Text(
              '${(viewModel.volume * 100).round()}%',
              textAlign: TextAlign.end,
            ),
          ),
      ],
    );
  }

  IconData _icon(double volume) {
    if (volume <= .001) return LucideIcons.volumeX;
    if (volume < .5) return LucideIcons.volume1;
    return LucideIcons.volume2;
  }
}

class DownloadButton extends StatelessWidget {
  const DownloadButton({super.key});

  @override
  Widget build(BuildContext context) {
    final viewModel = context.watch<PlayerViewModel>();
    if (viewModel.isDownloading) {
      return IconButton(
        onPressed: null,
        icon: SizedBox.square(
          dimension: 20,
          child: CircularProgressIndicator(
            value: viewModel.downloadProgress,
            strokeWidth: 2,
          ),
        ),
        tooltip: '正在下载',
      );
    }
    final track = viewModel.current;
    final qualityValues = track == null
        ? const <String>[]
        : viewModel.downloadQualityValues(track);
    final supportsQualitySelection =
        track != null &&
        track.source != TrackSource.webDav &&
        track.source != TrackSource.local &&
        (track.sourceId?.isNotEmpty ?? false);
    return PopupMenuButton<String>(
      enabled: track != null,
      tooltip: '选择音质并下载',
      icon: const Icon(LucideIcons.download),
      onSelected: (value) => viewModel.downloadTrackAtQuality(track!, value),
      itemBuilder: (context) => [
        if (supportsQualitySelection)
          for (final quality in qualityValues)
            PopupMenuItem(
              value: quality,
              child: Row(
                children: [
                  Icon(_qualityIcon(quality), size: 20),
                  const SizedBox(width: 10),
                  Text(viewModel.downloadQualityLabel(quality)),
                ],
              ),
            )
        else
          PopupMenuItem(
            value: track?.source == TrackSource.local
                ? 'original'
                : viewModel.playbackQuality.sourceValue,
            child: const Row(
              children: [
                Icon(LucideIcons.fileAudio, size: 20),
                SizedBox(width: 10),
                Text('原始音质（由音源决定）'),
              ],
            ),
          ),
      ],
    );
  }

  IconData _qualityIcon(String quality) => switch (quality) {
    '128k' => LucideIcons.music2,
    '320k' => LucideIcons.audioWaveform,
    'flac' || 'ape' || 'wav' => LucideIcons.gem,
    _ => LucideIcons.fileAudio,
  };
}

class FloatingLyricsButton extends StatelessWidget {
  const FloatingLyricsButton({super.key});

  @override
  Widget build(BuildContext context) {
    final viewModel = context.watch<PlayerViewModel>();
    final isAndroid = Theme.of(context).platform == TargetPlatform.android;
    final label = isAndroid ? '悬浮窗歌词' : '桌面歌词';
    final enabled = viewModel.floatingLyricsEnabled;
    return IconButton(
      key: const ValueKey('floatingLyricsToggle'),
      onPressed: () => viewModel.setFloatingLyrics(!enabled),
      icon: Icon(enabled ? LucideIcons.captions : LucideIcons.captions),
      color: enabled ? Theme.of(context).colorScheme.primary : null,
      tooltip: enabled ? '关闭$label' : '开启$label',
    );
  }
}
