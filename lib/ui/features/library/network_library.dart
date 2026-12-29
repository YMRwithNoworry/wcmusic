import 'dart:async';
import 'package:flutter/material.dart';
import 'package:provider/provider.dart';
import '../../../data/services/dav_service.dart';
import '../player/player_view_model.dart';

class NetworkLibrary extends StatefulWidget {
  const NetworkLibrary({super.key});
  @override
  State<NetworkLibrary> createState() => _NetworkLibraryState();
}

class _NetworkLibraryState extends State<NetworkLibrary> {
  List<Json> mounts = [], files = [];
  Json? selected;
  String path = '', status = '';
  bool busy = false, scanning = false;
  Timer? poll;
  @override
  void initState() {
    super.initState();
    run(refresh);
  }

  @override
  void dispose() {
    poll?.cancel();
    super.dispose();
  }

  Future<void> run(Future<void> Function() action) async {
    if (busy) return;
    setState(() {
      busy = true;
      status = '';
    });
    try {
      await action();
    } catch (e) {
      status = e.toString();
    } finally {
      poll?.cancel();
      if (mounted) {
        setState(() {
          busy = false;
          scanning = false;
        });
      }
    }
  }

  Future<void> refresh() async {
    mounts = List<Json>.from(await DavService.call('mounts'));
  }

  Future<void> browse(Json m, String next) async {
    final rows = List<Json>.from(
      await DavService.call('list', id: m['id'], path: next),
    );
    files = rows;
    selected = m;
    path = next;
  }

  Future<void> sync(String id) async {
    final tracks = (await DavService.call('tracks', id: id) as List)
        .cast<Json>()
        .map(DavService.track)
        .toList();
    if (mounted) await context.read<PlayerViewModel>().updateDav(id, tracks);
  }

  Future<void> scan() async {
    final id = selected!['id'] as String;
    setState(() => scanning = true);
    poll = Timer.periodic(const Duration(milliseconds: 500), (_) async {
      final n = await DavService.call('progress', id: id);
      if (mounted && scanning) setState(() => status = '已扫描 $n 首');
    });
    final result = await DavService.call('scan', id: id, path: path);
    await sync(id);
    status = '扫描完成，共 ${result.length} 首';
  }

  Future<void> edit([Json? old]) async {
    final id = old?['id'] ?? await DavService.call('new');
    final fields = {
      'name': '名称',
      'server': '服务器地址 https://…',
      'user': '用户名',
      'password': '密码',
      'root': '根目录 /',
    };
    final inputs = <String, String>{
      for (final k in fields.keys) k: old?[k] ?? '',
    };
    bool open = old?['openlist'] ?? false,
        enrich = old?['enrich'] ?? false,
        waiting = false;
    String feedback = '';
    if (!mounted) return;
    final saved = await showDialog<bool>(
      context: context,
      barrierDismissible: false,
      builder: (ctx) => StatefulBuilder(
        builder: (ctx, update) {
          Future<void> submit(String op) async {
            update(() {
              waiting = true;
              feedback = '';
            });
            final m = {
              'id': id,
              'openlist': open,
              'enrich': enrich,
              for (final k in fields.keys)
                if (k != 'password') k: inputs[k]!.trim(),
            };
            try {
              await DavService.call(
                op,
                id: id,
                mount: m,
                password: inputs['password']!,
              );
              if (!ctx.mounted) return;
              if (op == 'test') {
                feedback = '连接成功';
              } else {
                Navigator.pop(ctx, true);
              }
            } catch (e) {
              feedback = e.toString();
            } finally {
              if (ctx.mounted) update(() => waiting = false);
            }
          }

          return AlertDialog(
            title: Text(old == null ? '添加网络曲库' : '编辑网络曲库'),
            content: SingleChildScrollView(
              child: Column(
                mainAxisSize: MainAxisSize.min,
                children: [
                  for (final e in fields.entries)
                    TextFormField(
                      initialValue: inputs[e.key],
                      onChanged: (v) => inputs[e.key] = v,
                      obscureText: e.key == 'password',
                      decoration: InputDecoration(
                        labelText: e.value,
                        hintText: e.key == 'password' && old != null
                            ? '请重新输入密码'
                            : null,
                      ),
                    ),
                  SwitchListTile(
                    title: const Text('OpenList / AList · /dav'),
                    value: open,
                    onChanged: (v) => update(() => open = v),
                  ),
                  SwitchListTile(
                    title: const Text('在线补全歌曲信息'),
                    value: enrich,
                    onChanged: (v) => update(() => enrich = v),
                  ),
                  Text(feedback),
                ],
              ),
            ),
            actions: [
              TextButton(
                onPressed: waiting ? null : () => Navigator.pop(ctx),
                child: const Text('取消'),
              ),
              TextButton(
                onPressed: waiting ? null : () => submit('test'),
                child: const Text('测试连接'),
              ),
              FilledButton(
                onPressed: waiting ? null : () => submit('save'),
                child: const Text('保存'),
              ),
            ],
          );
        },
      ),
    );
    if (saved == true) {
      await refresh();
      await sync(id);
    }
  }

  Future<void> remove(Json m) async {
    if (await showDialog<bool>(
          context: context,
          builder: (ctx) => AlertDialog(
            title: Text('移除 ${m["name"]}？'),
            content: const Text('仅删除本地索引和登录凭据，保留远端文件。'),
            actions: [
              TextButton(
                onPressed: () => Navigator.pop(ctx),
                child: const Text('取消'),
              ),
              TextButton(
                onPressed: () => Navigator.pop(ctx, true),
                child: const Text('移除'),
              ),
            ],
          ),
        ) !=
        true) {
      return;
    }
    await DavService.call('delete', id: m['id']);
    await sync(m['id']);
    await refresh();
  }

  @override
  Widget build(BuildContext context) {
    final mount = selected;
    return PopScope(
      canPop: !scanning,
      child: Scaffold(
        appBar: AppBar(
          title: const Text('网络曲库'),
          actions: [
            if (mount == null)
              IconButton(
                onPressed: busy ? null : () => run(() => edit()),
                icon: const Icon(Icons.add),
                tooltip: '添加挂载',
              ),
            IconButton(
              onPressed: busy
                  ? null
                  : () => run(
                      mount == null ? refresh : () => browse(mount, path),
                    ),
              icon: const Icon(Icons.refresh),
            ),
          ],
        ),
        body: Column(
          children: [
            if (busy) const LinearProgressIndicator(),
            if (status.isNotEmpty) Text(status),
            if (mount == null) ...[
              if (mounts.isEmpty && !busy)
                const Padding(
                  padding: EdgeInsets.all(24),
                  child: Text('点击 + 添加 WebDAV、NAS 或 OpenList 曲库'),
                ),
              Expanded(
                child: ListView(
                  children: [
                    for (final m in mounts)
                      ListTile(
                        leading: const Icon(Icons.cloud_outlined),
                        title: Text(m['name']),
                        subtitle: Text(m['server']),
                        onTap: () => run(() => browse(m, '')),
                        trailing: Row(
                          mainAxisSize: MainAxisSize.min,
                          children: [
                            IconButton(
                              onPressed: () => run(() => edit(m)),
                              icon: const Icon(Icons.edit_outlined),
                            ),
                            IconButton(
                              onPressed: () => run(() => remove(m)),
                              icon: const Icon(Icons.delete_outline),
                            ),
                          ],
                        ),
                      ),
                  ],
                ),
              ),
            ] else ...[
              ListTile(
                leading: const Icon(Icons.arrow_upward),
                title: Text('/$path'),
                onTap: busy
                    ? null
                    : () {
                        if (path.isEmpty) {
                          setState(() => selected = null);
                        } else {
                          run(
                            () => browse(
                              mount,
                              path
                                  .split('/')
                                  .take(path.split('/').length - 1)
                                  .join('/'),
                            ),
                          );
                        }
                      },
                trailing: TextButton(
                  onPressed: scanning
                      ? () => DavService.call('cancel', id: mount['id'])
                      : busy
                      ? null
                      : () => run(scan),
                  child: Text(scanning ? '取消扫描' : '扫描入库'),
                ),
              ),
              Expanded(
                child: ListView.builder(
                  itemCount: files.length,
                  itemBuilder: (_, i) {
                    final f = files[i];
                    final dir = f['dir'] == true;
                    return ListTile(
                      leading: Icon(
                        dir ? Icons.folder_outlined : Icons.audio_file,
                      ),
                      title: Text(f['name']),
                      subtitle: Text(
                        '${dir ? "目录" : "${f["size"]} B · ${f["name"].split(".").last}"}  ${f["modified"]}',
                      ),
                      onTap: busy
                          ? null
                          : dir
                          ? () => run(() => browse(mount, f['path']))
                          : f['track'] == null
                          ? null
                          : () => run(() async {
                              final vm = context.read<PlayerViewModel>();
                              final songs = files
                                  .map((e) => e['track'])
                                  .whereType<Json>()
                                  .map(DavService.track)
                                  .toList();
                              await vm.playDirectory(songs, f['path']);
                            }),
                    );
                  },
                ),
              ),
            ],
          ],
        ),
      ),
    );
  }
}
