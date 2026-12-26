import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_api/stube_api.dart' show StubeClient;
import 'package:stube_core/desktop_folder.dart';
import 'package:stube_core/mac_journal.dart';
import 'package:stube_core/offline_draft.dart';
import 'package:stube_core/reviewed_edit.dart';
import 'package:test/test.dart';

void main() {
  const parent = '00000000-0000-4000-8000-000000000001';
  const folder = 'stube:files:folder:$parent';
  const id = 'stube:files:file:00000000-0000-4000-8000-000000000002';
  const name = 'Trip.txt';
  final VerifiedDocument doc = (
    id: id,
    name: name,
    hash: digest([1]),
    version: 3,
  );
  late Directory base;
  late int status, finalStatus, live, server;
  late bool active, allow, loseReply, hidden;
  late String identity, entry;
  late List<String> events, keys, bodies;
  void Function()? duringConsent, duringCheck, afterTransfer;
  setUp(() async {
    base = await Directory.systemTemp.createTemp();
    status = 204;
    finalStatus = 200;
    live = 2;
    server = 1;
    active = allow = true;
    loseReply = hidden = false;
    identity = 'inode-1';
    entry = name;
    events = [];
    keys = [];
    bodies = [];
    duringConsent = duringCheck = afterTransfer = null;
  });
  tearDown(() => base.deleteSync(recursive: true));
  Future<EditOutcome> run() {
    final client = StubeClient(
      baseUrl: Uri.https('example.org'),
      httpClient: MockClient((request) async {
        if (request.method == 'GET') {
          events.add('stat');
          return http.Response(
            jsonEncode({
              'id': id,
              'kind': 'file',
              'origin': 'managed',
              'name': name,
              'parent': hidden ? null : folder,
              'content_version': server == 1 ? 3 : 4,
              'blake3': digest([server]),
            }),
            200,
            headers: {'content-type': 'application/json'},
          );
        }
        expect(request.method, 'PUT');
        expect(
          request.url.path,
          '/api/files/v1/files/${id.split(':').last}/content',
        );
        expect(request.headers['if-match'], '"3"');
        final body = jsonDecode(request.body) as Map;
        if (body.containsKey('check')) {
          events.add('check');
          expect(body, {
            'check': {'parent': parent, 'name': name},
          });
          expect(request.headers.containsKey('idempotency-key'), isFalse);
          duringCheck?.call();
          if (status == 0) throw http.ClientException('offline');
          return http.Response('', status);
        }
        events.add('guard');
        expect(body, {
          'guarded': {
            'parent': parent,
            'name': name,
            'blob': digest([2]),
          },
        });
        keys.add(request.headers['idempotency-key']!);
        bodies.add(request.body);
        if (finalStatus == 200) server = 2;
        if (loseReply) throw http.ClientException('lost reply');
        return http.Response('{}', finalStatus);
      }),
    );
    return ReviewedEdit(
      client: client,
      base: base,
      folder: folder,
      document: doc,
      active: () => active,
      read: () async =>
          (name: entry, identity: identity, bytes: Uint8List.fromList([live])),
      confirm: (review) async {
        events.add('consent');
        expect(review.document, doc);
        expect(review.folder, folder);
        duringConsent?.call();
        return allow;
      },
      transferOnce: (bytes) async {
        events.add('bytes');
        expect(bytes, [2]);
        afterTransfer?.call();
      },
    ).attempt();
  }

  test('malformed_intent_is_retained_without_requests', () async {
    await OfflineDraft.stage(base, folder, doc, [2]);
    final intent = File('${base.path}/pending/intent');
    final fields =
        jsonDecode(await intent.readAsString()) as Map<String, dynamic>;
    for (final damaged in [
      '{}',
      '[]',
      jsonEncode({...fields, 'version': '3'}),
      jsonEncode({...fields, 'bytes': null}),
    ]) {
      await intent.writeAsString(damaged);
      await expectLater(OfflineDraft.restore(base), throwsFormatException);
      expect(await run(), EditOutcome.retained);
      expect(await intent.readAsString(), damaged);
      expect(events, isEmpty);
    }
  });
  test('only_confirmed_documents_publish', () async {
    allow = false;
    await run();
    expect(events, contains('consent'));
    expect(events, isNot(contains('bytes')));
    expect(keys, isEmpty);
    expect(await OfflineDraft.restore(base), isNull);
  });
  test('check_now_verifies_both_copies', () async {
    expect(await run(), EditOutcome.verified);
    expect(events, ['stat', 'consent', 'check', 'bytes', 'guard', 'stat']);
    expect(keys.single, matches(RegExp(r'^"[A-Za-z0-9_-]{32}"$')));
  });
  test('same_byte_atomic_replacement_invalidates_consent', () async {
    duringConsent = () => identity = 'new-inode';
    expect(await run(), EditOutcome.review);
    expect(live, 2);
    expect(events, ['stat', 'consent']);
    expect(await OfflineDraft.restore(base), isNull);
  });
  test('substituted_file_requires_consent', () async {
    for (final change in [
      () => identity = 'other',
      () => entry = 'trip.txt',
      () => live = 3,
      () => active = false,
    ]) {
      identity = 'inode-1';
      entry = name;
      live = 2;
      active = true;
      duringCheck = change;
      await run();
      expect(events, isNot(contains('bytes')));
      expect(keys, isEmpty);
    }
  });
  test('readable_revoked_write_sends_zero_bytes', () async {
    status = 403;
    await run();
    expect(events, contains('check'));
    expect(events, isNot(contains('bytes')));
    expect(keys, isEmpty);
  });
  test('unsupported_server_stays_receive_only', () async {
    for (status in [0, 200, 201, 302, 400, 404, 409, 412, 500]) {
      events.clear();
      await run();
      expect(events, contains('check'));
      expect(events, isNot(contains('bytes')));
      expect(keys, isEmpty);
    }
  });
  test('hidden_parent_blocks_even_a_direct_editor', () async {
    hidden = true;
    await run();
    expect(events, ['stat']);
  });
  test('legacy_refusal_never_downgrades_or_drops_draft', () async {
    finalStatus = 400;
    expect(await run(), isNot(EditOutcome.verified));
    expect(keys, hasLength(1));
    expect(await OfflineDraft.restore(base), isNotNull);
  });
  test('resume_requires_fresh_204_and_final_guard', () async {
    loseReply = true;
    finalStatus = 503;
    await run();
    loseReply = false;
    status = 412;
    await run();
    expect(keys, hasLength(1));
    status = 204;
    finalStatus = 200;
    expect(await run(), EditOutcome.verified);
    expect(events.where((e) => e == 'check'), hasLength(3));
    expect(events.where((e) => e == 'bytes'), hasLength(2));
    expect(keys.last, keys.first);
    expect(bodies.last, bodies.first);
  });
  test('lost_success_does_not_send_a_later_edit', () async {
    loseReply = true;
    await run();
    loseReply = false;
    live = 3;
    expect(await run(), EditOutcome.laterEdit);
    expect(keys, hasLength(1));
    expect(live, 3);
  });
  test('final_guard_refusal_retains_the_exact_intent', () async {
    finalStatus = 412;
    expect(await run(), EditOutcome.retained);
    expect(events, ['stat', 'consent', 'check', 'bytes', 'guard']);
    final saved = await OfflineDraft.restore(base);
    expect(jsonEncode(saved!.key), keys.single);
    expect(saved.body, bodies.single);
    expect(await (await saved.recover(base)).readAsBytes(), [2]);
  });
  test('local_edit_during_transfer_blocks_final_put', () async {
    afterTransfer = () => live = 3;
    expect(await run(), EditOutcome.review);
    expect(keys, isEmpty);
    expect(live, 3);
    final pending = await OfflineDraft.restore(base);
    expect(pending!.matches([2]), isTrue);
  });
  test('declining_retry_keeps_snapshot_without_reusing_approval', () async {
    status = 403;
    await run();
    events.clear();
    status = 204;
    allow = false;
    expect(await run(), EditOutcome.retained);
    expect(events, ['stat', 'consent']);
    expect(await OfflineDraft.restore(base), isNotNull);
  });
  test('stop_after_transfer_prevents_attachment', () async {
    afterTransfer = () => active = false;
    await run();
    expect(events, contains('bytes'));
    expect(keys, isEmpty);
    expect(await OfflineDraft.restore(base), isNotNull);
  });
}
