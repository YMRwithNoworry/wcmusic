import 'dart:async';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

abstract final class DiagnosticLog {
  static const _channel = MethodChannel('wcmusic/diagnostics');

  static void initialize() {
    if (!Platform.isAndroid) return;
    final previousError = FlutterError.onError;
    FlutterError.onError = (details) {
      failure('Flutter', details.exception, details.stack);
      previousError?.call(details);
    };
    final previousAsyncError = PlatformDispatcher.instance.onError;
    PlatformDispatcher.instance.onError = (error, stack) {
      failure('未捕获异常', error, stack);
      return previousAsyncError?.call(error, stack) ?? false;
    };

    var taps = 0;
    AppLifecycleListener(onResume: () => taps = 0);
    GestureBinding.instance.pointerRouter.addGlobalRoute((event) {
      if (event is PointerDownEvent) taps++;
      if (taps <= 8 &&
          (event is PointerDownEvent ||
              event is PointerUpEvent ||
              event is PointerCancelEvent)) {
        record('Flutter ${event.runtimeType} ${event.kind.name}');
      }
    });
    record('Flutter 初始化');
  }

  // 仅记录阶段、异常类型和代码位置，错误原文可能包含路径、搜索词或带凭据的 URL。
  static void failure(String stage, Object error, [StackTrace? stack]) {
    final location = stack
        ?.toString()
        .split('\n')
        .where(
          (line) =>
              line.contains('package:wcmusic/') ||
              line.contains('package:flutter/') ||
              line.contains('isolate_snapshot_instructions'),
        )
        .take(3)
        .join(' ');
    record('$stage 失败 ${error.runtimeType} ${location ?? ''}');
  }

  static void record(String event) {
    if (!Platform.isAndroid) return;
    unawaited(
      _channel.invokeMethod<void>('record', event).catchError((Object _) {
        // 日志通道故障不能影响启动或再次触发全局异常处理。
      }),
    );
  }

  static Future<bool> share() async =>
      await _channel.invokeMethod<bool>('share') ?? false;
}
