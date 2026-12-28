import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:stube_module/src/module_bridge.dart';

/// The bridge's `openModule`: the app decides which routes it shows.
void main() {
  late List<String> scripts;
  late List<(String, String?)> asked;

  ModuleBridge make({bool? answer}) => ModuleBridge(
    moduleId: 'calendar',
    run: (script) async => scripts.add(script),
    handlers: ModuleBridgeHandlers(
      verifySession: (_, _) => true,
      onReady: (_) {},
      onFailed: (_, _) {},
      onUnauthenticated: () {},
      onNavigate: (_, {required replace}) {},
      onOpenModule: answer == null
          ? null
          : (id, path) {
              asked.add((id, path));
              return answer;
            },
    ),
  );

  Future<Map<String, Object?>> send(
    ModuleBridge bridge,
    String method, [
    Map<String, Object?> args = const {},
  ]) async {
    bridge.receive(jsonEncode({'id': 1, 'method': method, 'args': args}));
    await Future<void>.delayed(Duration.zero);
    final body = scripts.last.substring(
      'window.__stubeBridgeReply(1, '.length,
      scripts.last.length - 1,
    );
    return jsonDecode(body) as Map<String, Object?>;
  }

  Future<ModuleBridge> mounted({bool? answer}) async {
    final bridge = make(answer: answer);
    await send(bridge, 'session.verify', {
      'accountId': 'a',
      'householdId': 'h',
    });
    await send(bridge, 'ready', {'route': '/'});
    return bridge;
  }

  Object? code(Map<String, Object?> reply) =>
      (reply['error'] as Map<String, Object?>?)?['code'];

  const settings = {'moduleId': 'system:settings', 'path': '/app-passwords'};

  setUp(() {
    scripts = [];
    asked = [];
  });

  test('the app opens a route it knows', () async {
    final bridge = await mounted(answer: true);
    expect(code(await send(bridge, 'openModule', settings)), isNull);
    expect(asked, [('system:settings', '/app-passwords')]);
    expect(bridge.unavailable, isEmpty);
  });

  test('a route the app does not know is unavailable and counted', () async {
    for (final answer in [false, null]) {
      final bridge = await mounted(answer: answer);
      expect(code(await send(bridge, 'openModule', settings)), 'unavailable');
      expect(bridge.unavailable, {'openModule': 1});
    }
  });

  test('a page that is not mounted, or bad arguments, open nothing', () async {
    expect(
      code(await send(make(answer: true), 'openModule', settings)),
      'out-of-order',
    );
    final bridge = await mounted(answer: true);
    for (final args in [
      <String, Object?>{},
      {'moduleId': 7},
      {'moduleId': 'files', 'path': 7},
      {'moduleId': 'files', 'path': 'a' * 3000},
    ]) {
      expect(code(await send(bridge, 'openModule', args)), 'invalid-argument');
    }
    expect(asked, isEmpty);
  });
}
