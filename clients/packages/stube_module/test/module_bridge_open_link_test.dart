import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:stube_module/src/module_bridge.dart';

/// The bridge's `links.open`: only the page's own script, for a tapped link.
void main() {
  late List<String> scripts;
  late List<Uri> opened;

  ModuleBridge make({String? key}) => ModuleBridge(
    moduleId: 'contacts',
    linkKey: key,
    run: (script) async => scripts.add(script),
    handlers: ModuleBridgeHandlers(
      verifySession: (_, _) => true,
      onReady: (_) {},
      onFailed: (_, _) {},
      onUnauthenticated: () {},
      onNavigate: (_, {required replace}) {},
      onOpenLink: opened.add,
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

  Future<Object?> ask(ModuleBridge bridge, Map<String, Object?> args) async {
    final reply = await send(bridge, 'links.open', args);
    return (reply['error'] as Map<String, Object?>?)?['code'];
  }

  Future<ModuleBridge> mounted({String? key}) async {
    final bridge = make(key: key);
    await send(bridge, 'session.verify', {
      'accountId': 'a',
      'householdId': 'h',
    });
    await send(bridge, 'ready', {'route': '/'});
    return bridge;
  }

  setUp(() {
    scripts = [];
    opened = [];
  });

  test('a_tapped_number_or_address_opens', () async {
    final bridge = await mounted(key: 'k');
    for (final url in ['tel:%2B4912345', 'mailto:ada@example.test']) {
      expect(await ask(bridge, {'url': url, 'key': 'k'}), isNull);
      expect(opened.removeLast().toString(), url);
    }
  });

  test('a_request_without_the_pages_key_opens_nothing', () async {
    const url = 'tel:+4912345';
    final bridge = await mounted(key: 'k');
    expect(await ask(bridge, {'url': url}), 'denied');
    expect(await ask(bridge, {'url': url, 'key': 'x'}), 'denied');
    expect(await ask(await mounted(), {'url': url, 'key': null}), 'denied');
    expect(await ask(make(key: 'k'), {'url': url, 'key': 'k'}), 'denied');
    expect(opened, isEmpty);
  });

  test('only_one_number_or_address_opens', () async {
    final bridge = await mounted(key: 'k');
    for (final url in [
      'mailto:ada@example.test?bcc=eve@example.test',
      'sms:+4912345',
      'javascript:alert(1)',
      'https://example.test',
    ]) {
      expect(await ask(bridge, {'url': url, 'key': 'k'}), 'invalid-argument');
    }
    expect(opened, isEmpty);
  });
}
