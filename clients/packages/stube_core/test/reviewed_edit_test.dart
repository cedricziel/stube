import 'dart:async';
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
import 'package:stube_core/upload.dart';
import 'package:test/test.dart';

import 'support/fake_upload_server.dart';
import 'support/review_home.dart';

final class _Transport extends http.BaseClient {
  _Transport(this.uploads, this.files, this.hold);
  final Future<void> Function(http.BaseRequest) hold;
  final FakeUploadServer uploads;
  final http.Client files;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) {
    expect(request.url.host, 'example.org');
    if (request.url.path.startsWith('/api/v1/')) {
      expect(request.followRedirects, isFalse);
      // Like IOClient, let the caller interrupt a pending response.
      final abort = (request as http.Abortable).abortTrigger!;
      return Future.any([
        uploads.client.send(request),
        abort.then<http.StreamedResponse>(
          (_) => throw http.RequestAbortedException(request.url),
        ),
      ]);
    }
    return files.send(request).then((response) async {
      await hold(request);
      return response;
    });
  }
}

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
  late FakeUploadServer uploads;
  late UploadStateStore store;
  late ReviewedEdit edit;
  late Future<void> Function(http.BaseRequest) hold;
  final progress = <int>[];
  late int status, finalStatus, live, server;
  late bool active, allow, loseReply, hidden;
  late String finalBody;
  late String identity, entry;
  late List<String> events, keys, bodies;
  void Function()? duringConsent, duringCheck, afterTransfer;
  setUp(() async {
    base = await Directory.systemTemp.createTemp();
    progress.clear();
    hold = (_) async {};
    uploads = FakeUploadServer();
    store = InMemoryUploadStateStore();
    uploads.intercept = (request) {
      if (request.method == 'PATCH') {
        events.add('bytes');
        expect(request.body, [2]);
        afterTransfer?.call();
      }
      return null;
    };
    status = 204;
    finalStatus = 200;
    finalBody = '{}';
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
  Future<EditOutcome> run({List<int> extra = const []}) {
    final client = StubeClient(
      baseUrl: Uri.https('example.org'),
      httpClient: _Transport(
        uploads,
        MockClient((request) async {
          final listing = reviewHome(request.url.path, folder, 'Travel');
          if (listing != null) return listing;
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
          return http.Response(finalBody, finalStatus);
        }),
        hold,
      ),
    );
    edit = ReviewedEdit(
      client: client,
      base: base,
      folder: folder,
      document: doc,
      destination: 'Travel',
      active: () => active,
      read: () async => (
        name: entry,
        identity: identity,
        bytes: Uint8List.fromList([live, ...extra]),
      ),
      confirm: (review) async {
        events.add('consent');
        expect(review.document, doc);
        expect(review.folder, folder);
        duringConsent?.call();
        return allow;
      },
      store: store,
      onProgress: progress.add,
    );
    return edit.attempt();
  }

  test('interrupted_append_needs_new_consent_and_check_before_head', () async {
    uploads.intercept = (request) {
      if (request.method == 'PATCH') throw http.ClientException('offline');
      return null;
    };
    expect(await run(), EditOutcome.retained);
    final draft = (await OfflineDraft.restore(base))!;
    expect(draft.matches([2]), isTrue);
    expect(uploads.requests('HEAD'), isEmpty);
    expect(uploads.requests('PATCH'), hasLength(1));
    expect(keys, isEmpty);
    uploads.intercept = null;
    allow = false;
    await run();
    allow = true;
    status = 403;
    await run();
    expect(uploads.requests('HEAD'), isEmpty);
    expect(uploads.requests('PATCH'), hasLength(1));
    status = 204;
    expect(await run(), EditOutcome.verified);
    expect(events.where((e) => e == 'consent'), hasLength(4));
    expect(events.where((e) => e == 'check'), hasLength(3));
    expect(uploads.requests('HEAD'), hasLength(1));
    expect(uploads.requests('PATCH').last.body, [2]);
    expect(keys.single, jsonEncode(draft.key));
  });

  String full(String? scope) => jsonEncode({
    'type': 'urn:stube:problem:insufficient-storage',
    'title': 'Insufficient storage',
    'status': 507,
    'scope': ?scope,
  });

  test('an_upload_without_room_says_which_storage_is_full', () async {
    uploads.intercept = (request) => request.method == 'PATCH'
        ? http.StreamedResponse(
            Stream.value(utf8.encode(full('household'))),
            507,
            headers: {'content-type': 'application/problem+json'},
          )
        : null;
    expect(await run(), EditOutcome.noSpace);
    expect(edit.fullScope, 'household');
    expect(keys, isEmpty);
    expect((await OfflineDraft.restore(base))!.matches([2]), isTrue);
  });

  test('a_replacement_without_room_says_so_and_can_be_sent_again', () async {
    finalStatus = 507;
    finalBody = full('instance');
    expect(await run(), EditOutcome.noSpace);
    expect(edit.fullScope, 'instance');
    expect((await OfflineDraft.restore(base))!.matches([2]), isTrue);
    finalStatus = 200;
    finalBody = '{}';
    expect(await edit.attempt(), EditOutcome.verified);
    expect(edit.fullScope, isNull);
    expect(keys.toSet(), hasLength(1));
  });

  for (final (name, body) in [
    ('no_scope', full(null)),
    ('an_unknown_scope', full('moon')),
    ('no_problem', 'full'),
  ]) {
    test('a_507_with_${name}_names_no_storage', () async {
      finalStatus = 507;
      finalBody = body;
      expect(await run(), EditOutcome.noSpace);
      expect(edit.fullScope, isNull);
    });
  }

  for (final code in [307, 401, 403, 410, 503]) {
    test('append_${code}_does_not_redirect_restart_or_retry', () async {
      uploads.intercept = (request) => request.method == 'PATCH'
          ? http.StreamedResponse(
              const Stream.empty(),
              code,
              headers: {'location': 'https://other.invalid/copy'},
            )
          : null;
      expect(await run(), EditOutcome.retained);
      expect(uploads.uploadCount, 1);
      expect(uploads.requests('PATCH'), hasLength(1));
      expect(uploads.requests('HEAD'), isEmpty);
      expect(keys, isEmpty);
      expect((await OfflineDraft.restore(base))!.matches([2]), isTrue);
    });
  }

  test(
    'lost_append_reply_resumes_at_confirmed_offset_only_after_approval',
    () async {
      uploads.loseResponse = (request) => request.method == 'PATCH';
      expect(await run(), EditOutcome.retained);
      expect(uploads.requests('PATCH'), hasLength(1));
      expect(uploads.requests('HEAD'), isEmpty);
      expect(keys, isEmpty);
      uploads.loseResponse = null;
      uploads.intercept = null;
      expect(await run(), EditOutcome.verified);
      expect(events.where((e) => e == 'consent'), hasLength(2));
      expect(events.where((e) => e == 'check'), hasLength(2));
      expect(uploads.requests('HEAD'), hasLength(1));
      expect(uploads.requests('PATCH').last.body, isEmpty);
      expect(uploads.stored(uploadId(1)), [2]);
    },
  );

  test('stop_during_first_chunk_withholds_remaining_bytes', () async {
    uploads.limitExtra = ', max-append-size=1';
    afterTransfer = () => edit.stop();
    expect(await run(extra: [3]), EditOutcome.retained);
    expect(uploads.requests('PATCH').single.body, [2]);
    expect(keys, isEmpty);
    expect((await OfflineDraft.restore(base))!.matches([2, 3]), isTrue);
  });

  for (final stage in [
    'initial',
    'spaces',
    'children',
    'check',
    'guard',
    'verification',
  ]) {
    test('stop_during_${stage}_returns_before_late_response', () async {
      final draft = await OfflineDraft.stage(base, folder, doc, [2]);
      final stalled = Completer<http.BaseRequest>();
      final release = Completer<void>();
      hold = (request) async {
        final phase = reviewHome(request.url.path, folder, 'Travel') != null
            ? request.url.pathSegments.last
            : request.method == 'GET'
            ? (keys.isEmpty ? 'initial' : 'verification')
            : events.last;
        if (phase != stage) return;
        stalled.complete(request);
        await release.future;
      };
      final outcome = run();
      final request = await stalled.future.timeout(const Duration(seconds: 2));
      edit.stop();
      try {
        expect(
          await outcome.timeout(const Duration(seconds: 1)),
          EditOutcome.retained,
        );
        await (request as http.Abortable).abortTrigger!.timeout(
          const Duration(seconds: 1),
        );
      } finally {
        release.complete();
      }
      await Future<void>.delayed(Duration.zero);
      expect((await OfflineDraft.restore(base))!.key, draft.key);
      if (stage == 'verification' || stage == 'guard') {
        expect(keys, [jsonEncode(draft.key)]);
      } else {
        expect(keys, isEmpty);
        expect(uploads.seen, isEmpty);
      }
    });
  }

  test('stop_aborts_stalled_append_and_retains_snapshot', () async {
    final stalled = Completer<http.StreamedResponse>();
    uploads.intercept = (request) {
      if (request.method != 'PATCH') return null;
      edit.stop();
      return stalled.future;
    };
    expect(
      await run().timeout(const Duration(seconds: 3)),
      EditOutcome.retained,
    );
    stalled.complete(http.StreamedResponse(const Stream.empty(), 201));
    expect(uploads.requests('PATCH'), hasLength(1));
    expect(keys, isEmpty);
    expect((await OfflineDraft.restore(base))!.matches([2]), isTrue);
  });

  test('substitution_after_creation_withholds_the_body', () async {
    uploads.intercept = (request) {
      if (request.path == '/api/v1/uploads') identity = 'substitute';
      return null;
    };
    expect(await run(), EditOutcome.retained);
    expect(uploads.uploadCount, 1);
    expect(uploads.requests('PATCH'), isEmpty);
    expect(keys, isEmpty);
  });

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
    expect(progress.last, 1);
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
