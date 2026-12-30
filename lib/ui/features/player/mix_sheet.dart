import 'package:flutter/material.dart';
import 'package:provider/provider.dart';

import '../../../domain/models/multitrack.dart';
import 'player_view_model.dart';

Future<void> showMixSheet(BuildContext context) async {
  final model = context.read<PlayerViewModel>();
  await showModalBottomSheet<void>(
    context: context,
    isScrollControlled: true,
    useSafeArea: true,
    builder: (_) =>
        ChangeNotifierProvider.value(value: model, child: const _MixSheet()),
  );
  await model.saveMix();
}

class _MixSheet extends StatelessWidget {
  const _MixSheet();

  @override
  Widget build(BuildContext context) {
    final mix = context.select<PlayerViewModel, Multitrack>((vm) => vm.mix);
    final model = context.read<PlayerViewModel>();
    final colors = Theme.of(context).colorScheme;
    return SafeArea(
      top: false,
      child: FractionallySizedBox(
        heightFactor: .92,
        child: Column(
          children: [
            Padding(
              padding: const EdgeInsets.fromLTRB(20, 8, 8, 0),
              child: Row(
                children: [
                  Expanded(
                    child: Text(
                      '多轨音效',
                      style: Theme.of(context).textTheme.titleLarge,
                    ),
                  ),
                  Switch(
                    value: mix.enabled,
                    onChanged: (v) => model.setMix(mix.toggle(v)),
                  ),
                  IconButton(
                    tooltip: '关闭',
                    onPressed: () => Navigator.pop(context),
                    icon: const Icon(Icons.close),
                  ),
                ],
              ),
            ),
            Expanded(
              child: ListView(
                padding: const EdgeInsets.symmetric(horizontal: 16),
                children: [
                  Text(
                    '实时估算声部，可能有串音。拖动滑块即可试听。',
                    style: Theme.of(context).textTheme.bodySmall,
                  ),
                  const SizedBox(height: 8),
                  Wrap(
                    spacing: 6,
                    children: [
                      for (final preset in Multitrack.presets.entries)
                        ActionChip(
                          label: Text(preset.key),
                          onPressed: () => model.setMix(preset.value),
                        ),
                    ],
                  ),
                  for (var i = 0; i < 4; i++) ...[
                    const Divider(),
                    Row(
                      children: [
                        Expanded(
                          child: Text(
                            Multitrack.names[i],
                            style: Theme.of(context).textTheme.titleMedium,
                          ),
                        ),
                        for (final solo in [false, true])
                          TextButton(
                            style: TextButton.styleFrom(
                              backgroundColor:
                                  (solo ? mix.solo == i : mix.muted(i))
                                  ? colors.secondaryContainer
                                  : null,
                            ),
                            onPressed: () => model.setMix(
                              mix.adjust(
                                i,
                                toggleSolo: solo,
                                toggleMute: !solo,
                              ),
                            ),
                            child: Text(
                              solo
                                  ? (mix.solo == i ? '取消独听' : '独听')
                                  : (mix.muted(i) ? '取消静音' : '静音'),
                            ),
                          ),
                      ],
                    ),
                    Row(
                      children: [
                        for (final pan in [false, true])
                          Expanded(
                            child: Builder(
                              builder: (context) {
                                final value = pan ? mix.pan[i] : mix.levels[i];
                                final label = pan ? '声像' : '音量';
                                final display = !pan
                                    ? '$value%'
                                    : value == 0
                                    ? '居中'
                                    : '${value < 0 ? "左" : "右"} ${value.abs()}';
                                return Column(
                                  children: [
                                    Text(
                                      '$label  $display',
                                      style: Theme.of(
                                        context,
                                      ).textTheme.labelMedium,
                                    ),
                                    Semantics(
                                      label: '${Multitrack.names[i]}$label',
                                      child: Slider(
                                        value: value.toDouble(),
                                        min: pan ? -100 : 0,
                                        max: pan ? 100 : 150,
                                        divisions: pan ? 200 : 150,
                                        label: display,
                                        onChanged: (v) => model.setMix(
                                          model.mix.adjust(
                                            i,
                                            position: pan ? v.round() : null,
                                            level: pan ? null : v.round(),
                                          ),
                                        ),
                                      ),
                                    ),
                                  ],
                                );
                              },
                            ),
                          ),
                      ],
                    ),
                  ],
                ],
              ),
            ),
            Padding(
              padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 6),
              child: Row(
                mainAxisAlignment: MainAxisAlignment.spaceBetween,
                children: [
                  TextButton(
                    onPressed: () => model.setMix(const Multitrack()),
                    child: const Text('恢复原声'),
                  ),
                  FilledButton(
                    onPressed: () => Navigator.pop(context),
                    child: const Text('完成'),
                  ),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}
