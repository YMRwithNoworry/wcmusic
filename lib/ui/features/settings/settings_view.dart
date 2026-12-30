import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:provider/provider.dart';

import '../../../data/services/diagnostic_log.dart';
import '../../../domain/models/playback_quality.dart';
import '../../core/app_theme_controller.dart';
import '../../core/page_scaffold.dart';
import '../player/player_view_model.dart';
import 'feedback_dialog.dart';
import 'font_picker.dart';
import '../player/mix_sheet.dart';
import 'lyrics_style_controls.dart';

class SettingsView extends StatefulWidget {
  const SettingsView({super.key});

  @override
  State<SettingsView> createState() => _SettingsViewState();
}

class _SettingsViewState extends State<SettingsView> {
  bool _reduceMotion = false;
  bool _sharing = false;

  Future<void> _shareLog() async {
    if (_sharing) return;
    setState(() => _sharing = true);
    try {
      if (await DiagnosticLog.share()) return;
      if (!mounted) return;
      ScaffoldMessenger.of(
        context,
      ).showSnackBar(const SnackBar(content: Text('无法生成日志或打开分享面板')));
    } on Object catch (error) {
      DiagnosticLog.failure('分享日志', error);
      if (!mounted) return;
      ScaffoldMessenger.of(
        context,
      ).showSnackBar(const SnackBar(content: Text('无法打开分享面板，请稍后重试')));
    } finally {
      if (mounted) setState(() => _sharing = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final viewModel = context.watch<PlayerViewModel>();
    final a = viewModel.amll;
    final isAndroid = Theme.of(context).platform == TargetPlatform.android;
    return PageScaffold(
      title: '设置',
      subtitle: '保持安静，也保持可控',
      child: Column(
        children: [
          _SettingSection(
            title: '播放',
            children: [
              SwitchListTile(
                title: const Text('AMLL 流体背景'),
                value: a.flow,
                onChanged: (v) => viewModel.setAmll(a.copy(flow: v)),
              ),
              SwitchListTile(
                title: const Text('AMLL 歌词动效'),
                value: a.motion,
                onChanged: (v) => viewModel.setAmll(a.copy(motion: v)),
              ),
              SwitchListTile(
                title: const Text('非当前行歌词虚化'),
                value: a.blur,
                onChanged: (v) => viewModel.setAmll(a.copy(blur: v)),
              ),
              ListTile(
                title: const Text('流体动画质量'),
                trailing: DropdownButton<int>(
                  value: a.quality,
                  items: [
                    for (var i = 0; i < 4; i++)
                      DropdownMenuItem(
                        value: i,
                        child: Text(['自动', '高', '省电', '静态'][i]),
                      ),
                  ],
                  onChanged: (v) => viewModel.setAmll(a.copy(quality: v)),
                ),
              ),
              ListTile(
                title: Text('流体动画速度 · ${a.speed} 倍'),
                subtitle: Slider(
                  value: a.speed,
                  min: .25,
                  max: 2,
                  divisions: 7,
                  onChanged: (v) => viewModel.setAmll(a.copy(speed: v)),
                ),
              ),
              SwitchListTile(
                value: viewModel.backgroundPlayback,
                onChanged: viewModel.setBackgroundPlayback,
                title: const Text('关闭后继续播放'),
                subtitle: const Text('关闭窗口时隐藏到系统托盘'),
              ),
              SwitchListTile(
                value: viewModel.floatingLyricsEnabled,
                onChanged: viewModel.floatingLyricsService.isSupported
                    ? viewModel.setFloatingLyrics
                    : null,
                title: Text(isAndroid ? '悬浮窗歌词' : '桌面歌词'),
                subtitle: Text(
                  isAndroid ? '在其他应用上方和锁屏通知中同步显示歌词' : '在桌面置顶窗口中同步显示歌词',
                ),
              ),
              SwitchListTile(
                value: viewModel.lyricsStyle.showTranslation,
                onChanged: (value) => viewModel.updateLyricsStyle(
                  viewModel.lyricsStyle.copyWith(showTranslation: value),
                ),
                title: const Text('显示平台歌词翻译'),
                subtitle: const Text('有翻译时显示翻译；无翻译时保留原歌词'),
              ),
              if (!isAndroid) const LyricsStyleControls(),
              SwitchListTile(
                value: viewModel.songSourceFallback,
                onChanged: viewModel.setSongSourceFallback,
                title: const Text('歌曲换源'),
                subtitle: const Text('原平台无法播放时，尝试其他平台的同名歌曲'),
              ),
              if (isAndroid)
                ListTile(
                  title: const Text('多轨音效'),
                  subtitle: Text(
                    viewModel.mix.enabled ? '已开启 · 调节音量和声像' : '人声、鼓组、贝斯和其他伴奏',
                  ),
                  trailing: const Icon(Icons.tune),
                  onTap: () => showMixSheet(context),
                ),
              SwitchListTile(
                value: viewModel.spatialAudioEnabled,
                onChanged: viewModel.setSpatialAudioEnabled,
                title: const Text('空间音效'),
                subtitle: const Text('拓宽立体声声场，增强空间感'),
              ),
              ListTile(
                title: const Text('播放音量'),
                subtitle: Slider(
                  value: viewModel.volume,
                  onChanged: viewModel.setVolume,
                ),
                trailing: Text('${(viewModel.volume * 100).round()}%'),
              ),
            ],
          ),
          const SizedBox(height: 18),
          _SettingSection(
            title: '外观与辅助功能',
            children: [
              if (isAndroid) const FontSettings(),
              SwitchListTile(
                value: _reduceMotion,
                onChanged: (value) => setState(() => _reduceMotion = value),
                title: const Text('减少动态效果'),
                subtitle: const Text('保留状态反馈，关闭呼吸与大幅转场'),
              ),
              ListTile(
                title: const Text('主题模式'),
                subtitle: const Text('选择日间、夜间或跟随系统'),
              ),
              Padding(
                padding: const EdgeInsets.symmetric(horizontal: 8),
                child: SizedBox(
                  width: double.infinity,
                  child: SegmentedButton<ThemeMode>(
                    showSelectedIcon: false,
                    segments: const [
                      ButtonSegment(
                        value: ThemeMode.system,
                        icon: Icon(LucideIcons.monitorCog),
                        label: Text('系统'),
                      ),
                      ButtonSegment(
                        value: ThemeMode.light,
                        icon: Icon(LucideIcons.sun),
                        label: Text('日间'),
                      ),
                      ButtonSegment(
                        value: ThemeMode.dark,
                        icon: Icon(LucideIcons.moon),
                        label: Text('夜间'),
                      ),
                    ],
                    selected: {context.watch<AppThemeController>().mode},
                    onSelectionChanged: (selection) {
                      if (selection.isNotEmpty) {
                        context.read<AppThemeController>().setMode(
                          selection.first,
                        );
                      }
                    },
                  ),
                ),
              ),
            ],
          ),
          const SizedBox(height: 18),
          _SettingSection(
            title: '帮助与反馈',
            children: [
              if (isAndroid)
                ListTile(
                  leading: const Icon(LucideIcons.fileText),
                  title: const Text('日志'),
                  subtitle: const Text('分享运行日志，包含设备型号和应用版本'),
                  trailing: const Icon(LucideIcons.share2),
                  onTap: _sharing ? null : _shareLog,
                ),
              ListTile(
                leading: const Icon(LucideIcons.messageSquare),
                title: const Text('问题反馈'),
                subtitle: const Text('反馈将通过邮件送达开发者'),
                trailing: const Icon(LucideIcons.chevronRight),
                onTap: () => showDialog<void>(
                  context: context,
                  builder: (_) => const FeedbackDialog(),
                ),
              ),
              ListTile(
                title: const Text('播放音质'),
                subtitle: DropdownButton<PlaybackQuality>(
                  value: viewModel.playbackQuality,
                  isExpanded: true,
                  items: [
                    for (final quality in PlaybackQuality.values)
                      DropdownMenuItem(
                        value: quality,
                        child: Text(quality.label),
                      ),
                  ],
                  onChanged: (quality) {
                    if (quality != null) {
                      viewModel.setPlaybackQuality(quality);
                    }
                  },
                ),
              ),
            ],
          ),
          const SizedBox(height: 18),
          const _SettingSection(
            title: '关于',
            children: [
              ListTile(
                title: Text('WCMusic'),
                subtitle: Text('Flutter 3.44 · Rust 1.97 · 洛雪自定义源兼容层'),
              ),
            ],
          ),
        ],
      ),
    );
  }
}

class _SettingSection extends StatelessWidget {
  const _SettingSection({required this.title, required this.children});

  final String title;
  final List<Widget> children;

  @override
  Widget build(BuildContext context) {
    return Ink(
      width: double.infinity,
      padding: const EdgeInsets.fromLTRB(8, 16, 8, 8),
      decoration: BoxDecoration(
        color: Theme.of(context).colorScheme.surface,
        borderRadius: BorderRadius.circular(8),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: 12),
            child: Text(title, style: Theme.of(context).textTheme.titleLarge),
          ),
          const SizedBox(height: 6),
          ...children,
        ],
      ),
    );
  }
}
