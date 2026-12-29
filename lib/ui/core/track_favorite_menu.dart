import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:provider/provider.dart';

import '../../domain/models/track.dart';
import '../features/player/player_view_model.dart';

Future<void> showTrackFavoriteMenu(
  BuildContext context,
  Track track, {
  String? removableFolderId,
}) async {
  final viewModel = context.read<PlayerViewModel>();
  final removableFolderIndex = removableFolderId == null
      ? -1
      : viewModel.folders.indexWhere(
          (folder) => folder.id == removableFolderId,
        );
  final removableFolder = removableFolderIndex < 0
      ? null
      : viewModel.folders[removableFolderIndex];
  final supportsQualitySelection =
      track.source != TrackSource.webDav &&
      track.source != TrackSource.local &&
      (track.sourceId?.isNotEmpty ?? false);
  final qualityValues = viewModel.downloadQualityValues(track);
  final box = context.findRenderObject() as RenderBox?;
  if (box == null) return;
  final overlay =
      Navigator.of(context).overlay!.context.findRenderObject() as RenderBox;
  final position = box.localToGlobal(Offset.zero, ancestor: overlay);
  final action = await showMenu<String>(
    context: context,
    position: RelativeRect.fromLTRB(
      position.dx,
      position.dy,
      overlay.size.width - position.dx,
      overlay.size.height - position.dy,
    ),
    shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(8)),
    elevation: 8,
    items: [
      if (supportsQualitySelection)
        const PopupMenuItem(
          value: '__download_menu__',
          padding: EdgeInsets.symmetric(horizontal: 12, vertical: 8),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              Icon(LucideIcons.download, size: 20),
              SizedBox(width: 10),
              Text('下载', style: TextStyle(fontSize: 14)),
            ],
          ),
        )
      else
        const PopupMenuItem(
          value: '__download_original__',
          padding: EdgeInsets.symmetric(horizontal: 12, vertical: 8),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              Icon(LucideIcons.download, size: 20),
              SizedBox(width: 10),
              Text('下载 · 原始音质', style: TextStyle(fontSize: 14)),
            ],
          ),
        ),
      const PopupMenuDivider(height: 1),
      if (removableFolder?.trackIds.contains(track.id) ?? false)
        const PopupMenuItem(
          value: '__remove__',
          padding: EdgeInsets.symmetric(horizontal: 12, vertical: 8),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              Icon(LucideIcons.folderMinus, size: 20),
              SizedBox(width: 10),
              Text('移出当前文件夹', style: TextStyle(fontSize: 14)),
            ],
          ),
        ),
      for (final folder in viewModel.folders)
        PopupMenuItem(
          value: folder.id,
          padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              Icon(
                folder.trackIds.contains(track.id)
                    ? LucideIcons.circleCheck
                    : LucideIcons.folder,
                size: 20,
              ),
              const SizedBox(width: 10),
              Flexible(
                child: Text(
                  folder.trackIds.contains(track.id)
                      ? '${folder.name}（已收藏）'
                      : '收藏到 ${folder.name}',
                  overflow: TextOverflow.ellipsis,
                  style: const TextStyle(fontSize: 14),
                ),
              ),
            ],
          ),
        ),
      const PopupMenuItem(
        value: '__new__',
        padding: EdgeInsets.symmetric(horizontal: 12, vertical: 8),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            Icon(LucideIcons.folderPlus, size: 20),
            SizedBox(width: 10),
            Text('新建文件夹并收藏', style: TextStyle(fontSize: 14)),
          ],
        ),
      ),
    ],
  );
  if (action == null || !context.mounted) return;
  if (action == '__download_menu__') {
    final quality = await _showDownloadQualityPicker(
      context,
      viewModel,
      qualityValues,
    );
    if (quality != null && context.mounted) {
      await viewModel.downloadTrackAtQuality(track, quality);
    }
    return;
  }
  if (action == '__download_original__') {
    await viewModel.downloadTrack(track);
    return;
  }
  if (action == '__remove__' && removableFolder != null) {
    await viewModel.removeTrackFromFolder(removableFolder.id, track.id);
    return;
  }
  if (action == '__new__') {
    final name = await _promptFolderName(context);
    if (name == null || !context.mounted) return;
    final folder = await viewModel.createFolder(name);
    if (folder != null) await viewModel.favoriteTrack(folder.id, track);
    return;
  }
  await viewModel.favoriteTrack(action, track);
}

Future<String?> _showDownloadQualityPicker(
  BuildContext context,
  PlayerViewModel viewModel,
  List<String> qualities,
) {
  return showDialog<String>(
    context: context,
    builder: (context) => AlertDialog(
      title: const Text('选择下载音质'),
      content: SizedBox(
        width: 320,
        child: ListView.builder(
          shrinkWrap: true,
          itemCount: qualities.length,
          itemBuilder: (context, index) {
            final quality = qualities[index];
            return ListTile(
              leading: Icon(_downloadQualityIcon(quality)),
              title: Text(viewModel.downloadQualityLabel(quality)),
              subtitle: viewModel.isAggregateSourceMode
                  ? const Text('聚合音源将按此音质并发尝试')
                  : Text('使用 ${viewModel.selectedSource?.name ?? '当前音源'}'),
              onTap: () => Navigator.pop(context, quality),
            );
          },
        ),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context),
          child: const Text('取消'),
        ),
      ],
    ),
  );
}

IconData _downloadQualityIcon(String quality) => switch (quality) {
  '128k' => LucideIcons.music2,
  '320k' => LucideIcons.audioWaveform,
  'flac' || 'ape' || 'wav' => LucideIcons.gem,
  _ => LucideIcons.fileAudio,
};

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
          child: const Text('创建并收藏'),
        ),
      ],
    ),
  );
  controller.dispose();
  return name == null || name.isEmpty ? null : name;
}
