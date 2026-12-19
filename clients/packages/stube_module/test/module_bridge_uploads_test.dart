import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:stube_module/src/module_bridge.dart';
import 'package:stube_module/src/upload_claims.dart';

/// The bridge's `uploads.take` (mobile-apps A17): who may ask, when, and what a
/// refusal says. Which claims are the page's is the host's decision.
void main() {
  final claim = UploadClaim(
    name: 'report.pdf',
    type: 'application/pdf',
    blake3: 'a' * 64,
    size: 1234,
    claimExpiresAt: DateTime.utc(2026, 12, 19, 10, 30),
  );

  late List<String> scripts;
  late List<String> failures;
  late int takes;

  ModuleBridge make(
    List<UploadClaim> Function()? onTake, {
    bool verified = true,
  }) => ModuleBridge(
    moduleId: 'files',
    run: (script) async => scripts.add(script),
    handlers: ModuleBridgeHandlers(
      verifySession: (_, _) => verified,
      onReady: (_) {},
      onFailed: (code, _) => failures.add(code),
      onUnauthenticated: () {},
      onNavigate: (_, {required replace}) {},
      onTakeUploads: onTake == null
          ? null
          : () {
              takes++;
              return onTake();
            },
    ),
  );

  Future<void> send(
    ModuleBridge bridge,
    int id,
    String method, [
    Map<String, Object?>? args,
  ]) {
    bridge.receive(
      jsonEncode({'id': id, 'method': method, 'args': args ?? const {}}),
    );
    return Future<void>.delayed(Duration.zero);
  }

  Future<void> verify(ModuleBridge bridge) =>
      send(bridge, 1, 'session.verify', {
        'accountId': 'stube:core:account:0190c1c2-0000-7000-8000-000000000001',
        'householdId':
            'stube:core:household:0190c1c2-0000-7000-8000-000000000002',
      });

  Map<String, Object?> reply(int id) {
    final script = scripts.lastWhere(
      (s) => s.startsWith('window.__stubeBridgeReply($id,'),
    );
    final body = script.substring('window.__stubeBridgeReply($id, '.length);
    return jsonDecode(body.substring(0, body.length - 1))
        as Map<String, Object?>;
  }

  String code(int id) =>
      (reply(id)['error']! as Map<String, Object?>)['code']! as String;

  setUp(() {
    scripts = [];
    failures = [];
    takes = 0;
  });

  test('a_verified_page_takes_the_claims_as_the_sdk_shapes_them', () async {
    final bridge = make(() => [claim]);
    await verify(bridge);
    await send(bridge, 2, 'uploads.take');

    // `web/test/host.test.ts` feeds the page this same file.
    final fixture = jsonDecode(
      File('test/fixtures/uploads_take_reply.json').readAsStringSync(),
    );
    expect(reply(2)['result'], fixture);
  });

  test('without_a_handler_the_service_is_unavailable_and_counted', () async {
    final bridge = make(null);
    await verify(bridge);
    await send(bridge, 2, 'uploads.take');

    expect(code(2), 'unavailable');
    expect(bridge.unavailable, {'uploads.take': 1});
  });

  test('asking_before_the_session_is_verified_asks_nobody', () async {
    final bridge = make(() => [claim]);
    await send(bridge, 1, 'uploads.take');

    expect(code(1), 'out-of-order');
    expect(takes, 0);
    expect(scripts.join(), isNot(contains('a' * 64)));
  });

  test('a_session_that_did_not_match_asks_nobody', () async {
    final bridge = make(() => [claim], verified: false);
    await verify(bridge);
    await send(bridge, 2, 'uploads.take');

    expect(code(1), 'session-mismatch');
    expect(code(2), 'out-of-order');
    expect(takes, 0);
  });

  test('the_claims_are_taken_once_per_page', () async {
    final bridge = make(() => [claim]);
    await verify(bridge);
    await send(bridge, 2, 'uploads.take');
    await send(bridge, 3, 'uploads.take');

    expect(reply(2)['result'], isNotNull);
    expect(code(3), 'out-of-order');
    expect(takes, 1);
  });

  test('a_take_after_ready_asks_nobody', () async {
    final bridge = make(() => [claim]);
    await verify(bridge);
    await send(bridge, 2, 'ready', {'route': '/save'});
    await send(bridge, 3, 'uploads.take');

    expect(code(3), 'out-of-order');
    expect(takes, 0);
  });

  for (final entry in {
    UploadsRefusal.denied: 'denied',
    UploadsRefusal.stale: 'stale',
  }.entries) {
    test('a_${entry.value}_refusal_answers_its_code_and_no_claim', () async {
      final bridge = make(() => throw UploadsRefused(entry.key));
      await verify(bridge);
      await send(bridge, 2, 'uploads.take');

      expect(code(2), entry.value);
      expect(reply(2)['result'], isNull);
    });
  }

  test('any_other_failure_answers_failed_without_its_detail', () async {
    final bridge = make(() => throw StateError('secret ${claim.blake3}'));
    await verify(bridge);
    await send(bridge, 2, 'uploads.take');

    expect(code(2), 'failed');
    expect(scripts.join(), isNot(contains('secret')));
    expect(scripts.join(), isNot(contains('a' * 64)));
  });

  test('the_page_may_report_why_the_claims_failed_it', () async {
    for (final failure in ['uploads-denied', 'uploads-stale']) {
      final fresh = make(() => [claim]);
      await verify(fresh);
      await send(fresh, 5, 'failed', {'code': failure, 'message': 'x'});
    }

    expect(failures, ['uploads-denied', 'uploads-stale']);
  });
}
