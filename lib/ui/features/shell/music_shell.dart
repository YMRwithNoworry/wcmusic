import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:provider/provider.dart';

import '../home/home_view.dart';
import '../library/library_view.dart';
import '../player/now_playing_view.dart';
import '../player/player_bar.dart';
import '../player/player_view_model.dart';
import '../playlists/playlists_view.dart';
import '../rankings/rankings_view.dart';
import '../settings/settings_view.dart';
import '../search/search_view.dart';
import '../sources/sources_view.dart';

class MusicShell extends StatefulWidget {
  const MusicShell({super.key});

  @override
  State<MusicShell> createState() => _MusicShellState();
}

class _MusicShellState extends State<MusicShell> {
  int _index = 0;

  static const _destinations = [
    (icon: LucideIcons.sparkles, selected: LucideIcons.sparkles, label: '此刻'),
    (icon: LucideIcons.search, selected: LucideIcons.search, label: '搜索'),
    (
      icon: LucideIcons.chartNoAxesColumnIncreasing,
      selected: LucideIcons.chartNoAxesColumnIncreasing,
      label: '榜单',
    ),
    (
      icon: LucideIcons.library,
      selected: LucideIcons.library,
      label: '曲库',
    ),
    (
      icon: LucideIcons.listMusic,
      selected: LucideIcons.listMusic,
      label: '歌单',
    ),
    (icon: LucideIcons.puzzle, selected: LucideIcons.puzzle, label: '音源'),
    (icon: LucideIcons.slidersHorizontal, selected: LucideIcons.slidersHorizontal, label: '设置'),
  ];

  static const _pages = [
    HomeView(),
    SearchView(),
    RankingsView(),
    LibraryView(),
    PlaylistsView(),
    SourcesView(),
    SettingsView(),
  ];

  @override
  Widget build(BuildContext context) {
    return LayoutBuilder(
      builder: (context, constraints) {
        final desktop = constraints.maxWidth >= 860;
        final viewModel = context.watch<PlayerViewModel>();
        final content = AnimatedSwitcher(
          duration: const Duration(milliseconds: 360),
          switchInCurve: Curves.easeOutCubic,
          switchOutCurve: Curves.easeInCubic,
          transitionBuilder: (child, animation) => FadeTransition(
            opacity: animation,
            child: SlideTransition(
              position: Tween(
                begin: const Offset(.025, 0),
                end: Offset.zero,
              ).animate(animation),
              child: child,
            ),
          ),
          child: KeyedSubtree(key: ValueKey(_index), child: _pages[_index]),
        );

        return Scaffold(
          body: SafeArea(
            bottom: false,
            child: Row(
              children: [
                if (desktop)
                  _DesktopNavigation(index: _index, onChanged: _select),
                Expanded(
                  child: Column(
                    children: [
                      Expanded(child: content),
                      if (viewModel.current != null)
                        PlayerBar(onOpen: () => _openNowPlaying(context)),
                    ],
                  ),
                ),
              ],
            ),
          ),
          bottomNavigationBar: desktop
              ? null
              : NavigationBar(
                  selectedIndex: _index,
                  onDestinationSelected: _select,
                  destinations: [
                    for (final destination in _destinations)
                      NavigationDestination(
                        icon: Icon(destination.icon),
                        selectedIcon: Icon(destination.selected),
                        label: destination.label,
                      ),
                  ],
                ),
        );
      },
    );
  }

  void _select(int value) => setState(() => _index = value);

  void _openNowPlaying(BuildContext context) {
    Navigator.of(context).push(
      PageRouteBuilder<void>(
        transitionDuration: const Duration(milliseconds: 420),
        reverseTransitionDuration: const Duration(milliseconds: 320),
        pageBuilder: (_, animation, _) =>
            FadeTransition(opacity: animation, child: const NowPlayingView()),
      ),
    );
  }
}

class _DesktopNavigation extends StatelessWidget {
  const _DesktopNavigation({required this.index, required this.onChanged});

  final int index;
  final ValueChanged<int> onChanged;

  @override
  Widget build(BuildContext context) {
    return Container(
      width: 108,
      padding: const EdgeInsets.fromLTRB(12, 22, 12, 18),
      decoration: BoxDecoration(
        border: Border(
          right: BorderSide(
            color: Theme.of(context).dividerColor.withValues(alpha: .16),
          ),
        ),
      ),
      child: Column(
        children: [
          const _BrandMark(),
          const SizedBox(height: 30),
          Expanded(
            child: NavigationRail(
              selectedIndex: index,
              onDestinationSelected: onChanged,
              labelType: NavigationRailLabelType.all,
              destinations: [
                for (final destination in _MusicShellState._destinations)
                  NavigationRailDestination(
                    icon: Icon(destination.icon),
                    selectedIcon: Icon(destination.selected),
                    label: Text(destination.label),
                  ),
              ],
            ),
          ),
        ],
      ),
    );
  }
}

class _BrandMark extends StatelessWidget {
  const _BrandMark();

  @override
  Widget build(BuildContext context) {
    return Semantics(
      label: 'WCMusic',
      child: Container(
        width: 48,
        height: 48,
        decoration: BoxDecoration(
          color: Theme.of(context).colorScheme.primary,
          borderRadius: BorderRadius.circular(8),
        ),
        child: const Icon(LucideIcons.audioWaveform, color: Colors.white),
      ),
    );
  }
}
