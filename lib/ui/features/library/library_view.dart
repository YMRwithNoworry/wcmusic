import 'network_library.dart';
import 'package:file_selector/file_selector.dart';
import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:provider/provider.dart';
import '../../../domain/models/track.dart';
import '../../core/organic_artwork.dart';
import '../../core/page_scaffold.dart';
import '../../core/remote_artwork.dart';
import '../../core/track_favorite_menu.dart';
import '../player/player_view_model.dart';

class LibraryView extends StatelessWidget {
  const LibraryView({super.key});

  @override
  Widget build(BuildContext context) {
    final viewModel = context.watch<PlayerViewModel>();
    return PageScaffold(
      title: '曲库',
      actions: [
        IconButton(
          tooltip: '网络曲库',
          icon: const Icon(Icons.cloud_outlined),
          onPressed: () => Navigator.push(
            context,
            MaterialPageRoute(builder: (_) => const NetworkLibrary()),
          ),
        ),
        IconButton.filledTonal(
          onPressed: () => _createFolder(context),
          icon: const Icon(LucideIcons.folderPlus),
          tooltip: '新建文件夹',
        ),
        IconButton.filledTonal(
          onPressed: () => _showImportMenu(context),
          icon: const Icon(LucideIcons.folderPlus),
          tooltip: '添加本地音乐',
        ),
      ],
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          if (viewModel.folders.isNotEmpty)
            SizedBox(
              width: 220,
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [_FolderList(viewModel: viewModel)],
              ),
            ),
          if (viewModel.folders.isNotEmpty) const SizedBox(width: 20),
          Expanded(
            child: Column(
              children: [
                TextField(
                  onChanged: viewModel.setQuery,
                  decoration: const InputDecoration(
                    prefixIcon: Icon(LucideIcons.search),
                    hintText: '搜索歌曲、艺术家或专辑',
                  ),
                ),
                const SizedBox(height: 18),
                if (viewModel.visibleTracks.isEmpty)
                  const _EmptyLibrary()
                else
                  for (final track in viewModel.visibleTracks)
                    _TrackRow(track: track),
              ],
            ),
          ),
        ],
      ),
    );
  }

  Future<void> _showImportMenu(BuildContext context) async {
    final action = await showModalBottomSheet<String>(
      context: context,
      builder: (context) => SafeArea(
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            ListTile(
              leading: const Icon(LucideIcons.fileAudio),
              title: const Text('选择音乐文件'),
              subtitle: const Text('可一次选择多首歌曲'),
              onTap: () => Navigator.pop(context, 'files'),
            ),
            ListTile(
              leading: const Icon(LucideIcons.folderOpen),
              title: const Text('选择音乐文件夹'),
              subtitle: const Text('递归导入文件夹内的音频文件'),
              onTap: () => Navigator.pop(context, 'folder'),
            ),
          ],
        ),
      ),
    );
    if (!context.mounted) return;
    if (action == 'folder') {
      await _pickFolder(context);
    } else if (action == 'files') {
      await _pickAudioFiles(context);
    }
  }

  Future<void> _pickAudioFiles(BuildContext context) async {
    final viewModel = context.read<PlayerViewModel>();
    const audioTypes = XTypeGroup(
      label: '音频',
      extensions: ['mp3', 'flac', 'wav', 'm4a', 'aac', 'ogg', 'opus'],
      mimeTypes: ['audio/*'],
    );
    final files = await openFiles(acceptedTypeGroups: const [audioTypes]);
    await viewModel.importLocalAudio(
      files.map((file) => file.path).where((path) => path.isNotEmpty).toList(),
    );
  }

  Future<void> _pickFolder(BuildContext context) async {
    final folder = await getDirectoryPath(
      initialDirectory: null,
      confirmButtonText: '选择文件夹',
    );
    if (folder == null || !context.mounted) return;
    await context.read<PlayerViewModel>().importLocalAudio([folder]);
  }

  Future<void> _createFolder(BuildContext context) async {
    final name = await _promptFolderName(context);
    if (name == null) return;
    if (!context.mounted) return;
    final viewModel = context.read<PlayerViewModel>();
    await viewModel.createFolder(name);
    if (context.mounted && viewModel.message != null) {
      ScaffoldMessenger.of(context)
        ..hideCurrentSnackBar()
        ..showSnackBar(SnackBar(content: Text(viewModel.message!)));
    }
  }

  Future<String?> _promptFolderName(BuildContext context) async {
    final controller = TextEditingController();
    final name = await showDialog<String>(
      context: context,
      builder: (context) => AlertDialog(
        title: const Text('新建文件夹'),
        content: TextField(
          controller: controller,
          autofocus: true,
          decoration: const InputDecoration(hintText: '文件夹名称'),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context),
            child: const Text('取消'),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, controller.text.trim()),
            child: const Text('创建'),
          ),
        ],
      ),
    );
    controller.dispose();
    return name == null || name.isEmpty ? null : name;
  }
}

class _FolderList extends StatelessWidget {
  const _FolderList({required this.viewModel});

  final PlayerViewModel viewModel;

  @override
  Widget build(BuildContext context) {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        ListTile(
          selected: viewModel.selectedFolderId == null,
          onTap: () => viewModel.selectFolder(null),
          leading: const Icon(LucideIcons.music2),
          title: const Text('全部歌曲'),
          trailing: Text(
            '${viewModel.tracks.length}',
            style: Theme.of(context).textTheme.bodySmall,
          ),
          shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(8)),
        ),
        const Divider(height: 16),
        for (final folder in viewModel.folders)
          ListTile(
            selected: viewModel.selectedFolderId == folder.id,
            onTap: () => viewModel.selectFolder(folder.id),
            leading: const Icon(LucideIcons.folder),
            title: Text(
              folder.name,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
            ),
            trailing: Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                Text(
                  '${folder.trackIds.length}',
                  style: Theme.of(context).textTheme.bodySmall,
                ),
                const SizedBox(width: 4),
                IconButton(
                  icon: const Icon(LucideIcons.trash2, size: 18),
                  onPressed: () => _confirmDelete(context, folder.id),
                  tooltip: '删除文件夹',
                  visualDensity: VisualDensity.compact,
                ),
              ],
            ),
            shape: RoundedRectangleBorder(
              borderRadius: BorderRadius.circular(8),
            ),
          ),
      ],
    );
  }

  Future<void> _confirmDelete(BuildContext context, String id) async {
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: const Text('删除文件夹？'),
        content: const Text('只会移除文件夹，不会删除歌曲。'),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: const Text('取消'),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, true),
            child: const Text('删除'),
          ),
        ],
      ),
    );
    if (confirmed == true) await viewModel.deleteFolder(id);
  }
}

class _TrackRow extends StatelessWidget {
  const _TrackRow({required this.track});

  final Track track;

  @override
  Widget build(BuildContext context) {
    final viewModel = context.read<PlayerViewModel>();
    return InkWell(
      onTap: () => viewModel.playTrack(track),
      onSecondaryTap: () => showTrackFavoriteMenu(
        context,
        track,
        removableFolderId: viewModel.selectedFolderId,
      ),
      onLongPress: () => showTrackFavoriteMenu(
        context,
        track,
        removableFolderId: viewModel.selectedFolderId,
      ),
      borderRadius: BorderRadius.circular(8),
      child: Padding(
        padding: const EdgeInsets.symmetric(vertical: 9, horizontal: 8),
        child: Row(
          children: [
            track.artworkUri == null || track.artworkUri!.isEmpty
                ? OrganicArtwork(seed: track.id, size: 48)
                : SizedBox.square(
                    dimension: 48,
                    child: RemoteArtwork(
                      url: track.artworkUri!,
                      seed: track.id,
                    ),
                  ),
            const SizedBox(width: 14),
            Expanded(
              flex: 3,
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(
                    track.title,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: Theme.of(context).textTheme.titleLarge,
                  ),
                  Text(
                    track.artist,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                  ),
                ],
              ),
            ),
            if (MediaQuery.sizeOf(context).width > 650)
              Expanded(
                child: Text(
                  track.album,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                ),
              ),
            const SizedBox(width: 12),
            Text(_duration(track.duration)),
            IconButton(
              onPressed: () => showTrackFavoriteMenu(
                context,
                track,
                removableFolderId: viewModel.selectedFolderId,
              ),
              icon: const Icon(LucideIcons.ellipsis),
              tooltip: '更多',
            ),
          ],
        ),
      ),
    );
  }

  String _duration(Duration duration) {
    if (duration == Duration.zero) return '--:--';
    return '${duration.inMinutes}:${(duration.inSeconds % 60).toString().padLeft(2, '0')}';
  }
}

class _EmptyLibrary extends StatelessWidget {
  const _EmptyLibrary();

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 72),
      child: Column(
        children: [
          Icon(
            LucideIcons.music2,
            size: 42,
            color: Theme.of(context).colorScheme.primary,
          ),
          const SizedBox(height: 16),
          Text('没有找到声音', style: Theme.of(context).textTheme.headlineMedium),
        ],
      ),
    );
  }
}
