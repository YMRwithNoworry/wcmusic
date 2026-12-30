import 'package:file_selector/file_selector.dart';
import 'package:flutter/material.dart';
import 'package:provider/provider.dart';

import '../../../data/services/font_catalog.dart';
import '../../../data/services/font_library.dart';
import '../player/player_view_model.dart';

String _title(FontTarget target) => target == FontTarget.app ? '软件字体' : '歌词字体';

class FontSettings extends StatelessWidget {
  const FontSettings({super.key});

  @override
  Widget build(BuildContext context) {
    final model = context.watch<PlayerViewModel>();
    return Column(
      children: [
        for (final target in FontTarget.values)
          ListTile(
            leading: Icon(
              target == FontTarget.app
                  ? Icons.text_fields
                  : Icons.lyrics_outlined,
            ),
            title: Text(_title(target)),
            subtitle: Text(
              model.fonts.selected(target)?.name ?? '系统默认',
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
            ),
            trailing: const Icon(Icons.chevron_right),
            onTap: () => Navigator.of(context).push(
              MaterialPageRoute<void>(builder: (_) => _Picker(model, target)),
            ),
          ),
      ],
    );
  }
}

class _Picker extends StatefulWidget {
  const _Picker(this.model, this.target);
  final PlayerViewModel model;
  final FontTarget target;
  @override
  State<_Picker> createState() => _PickerState();
}

class _PickerState extends State<_Picker> {
  FontLibrary get fonts => widget.model.fonts;
  LocalFont? preview;
  List<LocalFont> local = [], system = [];
  bool busy = false;
  String query = '';
  String? error;
  double? progress;

  @override
  void initState() {
    super.initState();
    preview = fonts.selected(widget.target);
    _run(() async {
      local = await fonts.available();
      system = await fonts.available(system: true);
    });
  }

  Future<void> _run(Future<void> Function() action) async {
    if (busy) return;
    setState(() {
      busy = true;
      error = null;
    });
    try {
      await action();
    } on FormatException catch (e) {
      error = e.message;
    } on Object {
      error = '操作失败，请检查网络、文件或可用空间后重试';
    } finally {
      if (mounted) {
        setState(() {
          busy = false;
          progress = null;
        });
      }
    }
  }

  Future<void> _preview(LocalFont item) async {
    await fonts.load(item);
    preview = item;
  }

  Future<void> _import() => _run(() async {
    // Android 文件管理器常把字体标成通用二进制类型，选取后再检查格式。
    final file = await openFile();
    if (file == null) return;
    final item = await fonts.importFile(file.name, file.openRead());
    local = await fonts.available();
    await _preview(item);
  });

  Future<void> _download(OnlineFont item) => _run(() async {
    final font = await fonts.download(item, (v) {
      if (mounted &&
          (v == 0 || progress == null || v - progress! >= .01 || v == 1)) {
        setState(() => progress = v);
      }
    });
    local = await fonts.available();
    await _preview(font);
  });

  Future<void> _delete(LocalFont item) async {
    final ok = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text('移除「${item.name}」？'),
        content: const Text('只删除应用内副本，设备原文件会保留。'),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: const Text('取消'),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, true),
            child: const Text('移除'),
          ),
        ],
      ),
    );
    if (ok != true || !mounted) return;
    await _run(() async {
      await fonts.remove(item);
      if (preview?.path == item.path) preview = fonts.selected(widget.target);
      local = await fonts.available();
    });
  }

  Widget _item(LocalFont item, {bool removable = false}) {
    final active = FontTarget.values.where(
      (t) => fonts.selected(t)?.path == item.path,
    );
    return ListTile(
      title: Text(item.name, maxLines: 2, overflow: TextOverflow.ellipsis),
      selected: preview?.path == item.path,
      leading: Icon(
        preview?.path == item.path
            ? Icons.check_circle
            : Icons.font_download_outlined,
      ),
      subtitle: active.isEmpty ? null : Text(active.map(_title).join(' · ')),
      onTap: () => _run(() => _preview(item)),
      trailing: removable && active.isEmpty
          ? IconButton(
              tooltip: '移除字体',
              icon: const Icon(Icons.delete_outline),
              onPressed: () => _delete(item),
            )
          : null,
    );
  }

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final filtered = system
        .where((f) => f.name.toLowerCase().contains(query))
        .toList();
    final lyrics = widget.target == FontTarget.lyrics;
    return DefaultTabController(
      length: 3,
      child: Scaffold(
        resizeToAvoidBottomInset: false,
        appBar: AppBar(
          title: Text(_title(widget.target)),
          actions: [
            TextButton(
              onPressed: busy
                  ? null
                  : () => setState(() {
                      preview = null;
                      error = null;
                    }),
              child: const Text('系统默认'),
            ),
          ],
        ),
        body: SafeArea(
          child: Column(
            children: [
              if (MediaQuery.sizeOf(context).height >= 450)
                Container(
                  width: double.infinity,
                  padding: const EdgeInsets.all(16),
                  margin: const EdgeInsets.symmetric(horizontal: 16),
                  decoration: BoxDecoration(
                    color: scheme.surfaceContainerHighest,
                    borderRadius: BorderRadius.circular(16),
                  ),
                  child: Column(
                    children: [
                      Text(
                        preview?.name ?? '系统默认',
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: Theme.of(context).textTheme.labelLarge,
                      ),
                      const SizedBox(height: 8),
                      Text(
                        lyrics ? '微风吹过，星光落入眼中' : '我的音乐 · 最近播放',
                        textAlign: TextAlign.center,
                        maxLines: 2,
                        overflow: TextOverflow.ellipsis,
                        style: TextStyle(
                          fontFamily: preview?.family ?? 'Segoe UI',
                          fontSize: lyrics ? 23 : 20,
                          fontWeight: lyrics
                              ? FontWeight.w700
                              : FontWeight.w500,
                        ),
                      ),
                      Text(
                        'WCMusic  01:23 / 04:56',
                        style: TextStyle(
                          fontFamily: preview?.family ?? 'Segoe UI',
                          fontSize: 15,
                        ),
                      ),
                    ],
                  ),
                ),
              if (MediaQuery.sizeOf(context).height < 450)
                Text(
                  '我的音乐 · WCMusic 01:23',
                  style: TextStyle(
                    fontFamily: preview?.family ?? 'Segoe UI',
                    fontSize: 18,
                  ),
                  maxLines: 1,
                ),
              const TabBar(
                tabs: [
                  Tab(text: '我的字体'),
                  Tab(text: '系统字体'),
                  Tab(text: '在线字体'),
                ],
              ),
              if (busy) LinearProgressIndicator(value: progress),
              if (error != null)
                Padding(
                  padding: const EdgeInsets.all(8),
                  child: Text(error!, style: TextStyle(color: scheme.error)),
                ),
              Expanded(
                child: AbsorbPointer(
                  absorbing: busy,
                  child: TabBarView(
                    children: [
                      ListView(
                        children: [
                          ListTile(
                            leading: const Icon(
                              Icons.create_new_folder_outlined,
                            ),
                            title: const Text('从设备导入字体'),
                            subtitle: const Text(
                              'TTF、OTF、TTC · 最大 64 MB\n字体集合使用第一款字体',
                            ),
                            onTap: _import,
                          ),
                          for (final item in local)
                            _item(item, removable: true),
                        ],
                      ),
                      ListView(
                        children: [
                          Padding(
                            padding: const EdgeInsets.all(12),
                            child: TextField(
                              decoration: const InputDecoration(
                                prefixIcon: Icon(Icons.search),
                                hintText: '搜索设备字体',
                              ),
                              onChanged: (s) => setState(
                                () => query = s.trim().toLowerCase(),
                              ),
                            ),
                          ),
                          if (filtered.isEmpty && !busy)
                            Center(
                              child: Text(
                                system.isEmpty ? '系统未公开字体文件，可从设备导入' : '没有匹配的字体',
                              ),
                            ),
                          for (final item in filtered) _item(item),
                        ],
                      ),
                      ListView(
                        children: [
                          for (final item in fontCatalog)
                            Builder(
                              builder: (_) {
                                final existing = local
                                    .where((f) => f.id == item.hash)
                                    .firstOrNull;
                                return ListTile(
                                  leading: Icon(
                                    existing == null
                                        ? Icons.cloud_download_outlined
                                        : Icons.offline_pin_outlined,
                                  ),
                                  title: Text(item.name),
                                  subtitle: Text(
                                    '${item.source} · ${(item.size / 1048576).toStringAsFixed(1)} MB',
                                  ),
                                  trailing: Text(
                                    existing == null ? '下载' : '预览',
                                  ),
                                  selected: preview?.id == item.hash,
                                  onTap: existing == null
                                      ? () => _download(item)
                                      : () => _run(() => _preview(existing)),
                                );
                              },
                            ),
                          const Padding(
                            padding: EdgeInsets.all(16),
                            child: Text(
                              '来自 Adobe 和 Google Fonts 官方仓库。下载后可离线使用，软件和歌词共用一份字体文件。',
                            ),
                          ),
                        ],
                      ),
                    ],
                  ),
                ),
              ),
              Padding(
                padding: const EdgeInsets.all(12),
                child: SizedBox(
                  width: double.infinity,
                  child: FilledButton(
                    onPressed: busy
                        ? null
                        : () => _run(() async {
                            await widget.model.selectFont(
                              widget.target,
                              preview,
                            );
                            if (context.mounted) Navigator.pop(context);
                          }),
                    child: Text(
                      progress != null
                          ? '下载中 ${(progress! * 100).round()}%'
                          : '应用到${lyrics ? "歌词和悬浮歌词" : "软件界面"}',
                    ),
                  ),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
