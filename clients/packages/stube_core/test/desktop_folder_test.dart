import 'dart:async';
import 'dart:convert';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_api/stube_api.dart' show StubeClient;
import 'package:stube_core/desktop_folder.dart';
import 'package:stube_core/stube_core.dart';
import 'package:test/test.dart';

const root = 'stube:files:folder:00000000-0000-4000-8000-000000000001';
const folder = 'stube:files:folder:00000000-0000-4000-8000-000000000002';

const pairing = '019b0000-0000-7000-8000-000000abc123';

void main() {
  group('every file request asks for permission', () {
    late List<String> sent;
    late bool active;
    late int asked;
    ActiveTransport transport(Future<void> Function() permit) =>
        ActiveTransport(
          MockClient((request) async {
            sent.add('${request.method} ${request.url.path}');
            return http.Response('', 200);
          }),
          () => active,
          () {
            asked++;
            return permit();
          },
        );
    http.Request request(String method, String path) =>
        http.Request(method, Uri.https('example.org', path));
    setUp(() {
      sent = [];
      active = true;
      asked = 0;
    });

    for (final (method, path) in [
      ('GET', '/api/files/v1/files/f/content'),
      ('PUT', '/api/files/v1/files/f/content'),
      ('POST', '/api/v1/blobs/check'),
      ('POST', '/api/v1/uploads'),
      ('HEAD', '/api/v1/uploads/u'),
      ('PATCH', '/api/v1/uploads/u'),
      ('POST', '/api/files/v1/anything-new'),
    ]) {
      test('$method $path', () async {
        final refusing = transport(() async => throw const TransferBlocked());
        for (var attempt = 1; attempt <= 2; attempt++) {
          await expectLater(
            refusing.send(request(method, path)),
            throwsA(isA<TransferBlocked>()),
          );
          expect(asked, attempt);
        }
        expect(sent, isEmpty);
      });
    }

    for (final (method, path) in [
      ('GET', '/api/files/v1/folders/f/children'),
      ('GET', '/api/files/v1/folders/f/sync-pairings/p'),
      ('POST', '/api/files/v1/folders/f/sync-pairings/p/contact'),
      ('POST', '/api/files/v1/folders/f/sync-report'),
    ]) {
      test('$method $path needs none', () async {
        await transport(() async => throw const TransferBlocked())
            .send(request(method, path));
        expect((asked, sent.length), (0, 1));
      });
    }

    test('an abort during the check wins, even if it never answers', () async {
      final abort = Completer<void>();
      final sending = transport(() => Completer<void>().future).send(
        http.AbortableRequest(
          'PUT',
          Uri.https('example.org', '/api/files/v1/files/f/content'),
          abortTrigger: abort.future,
        ),
      );
      abort.complete();
      await expectLater(sending, throwsA(isA<http.RequestAbortedException>()));
      expect(sent, isEmpty);
    });

    for (final (status, row, expected) in [
      (
        200,
        {'pairing_id': pairing, 'state': 'reported'},
        PairingState.reported,
      ),
      (
        200,
        {'pairing_id': pairing, 'state': 'stop_requested'},
        PairingState.stopRequested,
      ),
      (200, {'pairing_id': pairing, 'state': 'paused'}, PairingState.unknown),
      (200, {'pairing_id': pairing, 'state': 'stopped'}, PairingState.stopped),
      (200, {'pairing_id': 'other', 'state': 'reported'}, PairingState.unknown),
      (404, <String, String>{}, PairingState.unknown),
      (503, <String, String>{}, PairingState.unknown),
    ]) {
      test('pairing state is $expected for $status $row', () async {
        final source = DesktopFolder(
          baseUrl: Uri.https('example.org'),
          httpClient: MockClient(
            (_) async => http.Response(
              jsonEncode({
                'label': 'work',
                'received_at': '2026-12-27T12:00:00Z',
                'stale': false,
                ...row,
              }),
              status,
            ),
          ),
          isCurrent: () => true,
        );
        expect(await source.pairingState(folder, pairing), expected);
      });
    }

    for (final (status, body) in [
      (404, '{}'),
      (200, '{}'),
      (200, '{"items":[{"pairing_id":"short"}]}'),
    ]) {
      test('a listing of $status $body does not offer pairing', () async {
        final source = DesktopFolder(
          baseUrl: Uri.https('example.org'),
          httpClient: MockClient((_) async => http.Response(body, status)),
          isCurrent: () => true,
        );
        await expectLater(source.pairings(folder), throwsA(anything));
      });
    }

    test('a household change during the check wins', () async {
      await expectLater(
        transport(() async => active = false)
            .send(request('PATCH', '/api/v1/uploads/u')),
        throwsStateError,
      );
      expect(sent, isEmpty);
    });
  });

  late DesktopFolder source;
  late bool active, denied, stop, changed, hidden, corrupt;
  late List<String> installed, reports;
  late int downloads;
  int? stopStatus;
  setUp(() {
    active = true;
    stopStatus = null;
    hidden = denied = stop = changed = corrupt = false;
    installed = [];
    reports = [];
    downloads = 0;
    source = DesktopFolder(
      baseUrl: Uri.https('example.org'),
      httpClient: MockClient((request) async {
        final path = request.url.path;
        if (request.method == 'POST') {
          expect(
            path,
            '/api/files/v1/folders/${folder.split(':').last}/sync-report',
          );
          expect(request.headers['Idempotency-Key'], isNotNull);
          final body = jsonDecode(request.body) as Map;
          expect(body.keys, ['state']);
          reports.add(body['state'] as String);
          if (stopStatus != null) active = false;
          return http.Response('', stopStatus ?? 204);
        }
        if (path.endsWith('/content')) {
          downloads++;
          if (hidden && downloads == 2) return http.Response('{}', 404);
          if (corrupt) return http.Response('oops', 200);
          if (stop) active = false;
          return http.Response('day', 200);
        }
        if (denied && path.contains(folder.split(':').last)) {
          return http.Response('{}', 403);
        }
        final items = path.endsWith('/spaces')
            ? [
                {'kind': 'home', 'root': root},
              ]
            : path.contains(root.split(':').last)
            ? [
                {
                  'kind': 'folder',
                  'parent': root,
                  'id': folder,
                  'name': 'Trip',
                  'origin': 'managed',
                },
              ]
            : [
                for (final n in [3, 4])
                  {
                    'kind': 'file',
                    'id':
                        'stube:files:file:00000000-0000-4000-8000-00000000000$n',
                    'parent': folder,
                    'name': '$n.txt',
                    'origin': 'managed',
                    'size': 3,
                    'blake3': digest(utf8.encode('day')),
                  },
              ];
        return http.Response(
          jsonEncode({'items': items, 'next_cursor': null}),
          200,
          headers: {'content-type': 'application/json'},
        );
      }),
      isCurrent: () => active,
    );
  });
  Future<CopyResult> run() => source.receive(
    folder,
    prepare: () async {
      installed.add('ready');
    },
    install: (node, bytes) async {
      expect(utf8.decode(bytes), 'day');
      installed.add(node.name);
      return !changed;
    },
    progress: (_, _) {},
  );
  for (final status in [409, 204]) {
    test('stop_during_report_$status', () async {
      stopStatus = status;
      await expectLater(run(), throwsStateError);
      expect(reports, ['checked']);
    });
  }
  test('invalid_binding_cannot_report', () async {
    expect(await source.disconnected('$folder/../other'), isFalse);
    expect(reports, isEmpty);
  });
  test('receive_verified_home', () async {
    expect((await source.folders()).single.name, 'Trip');
    expect((await run()).verified, 2);
    expect(installed, ['ready', '3.txt', '4.txt']);
    expect(reports, ['checked']);
  });
  test('denial_stops_receive', () async {
    denied = true;
    await expectLater(run(), throwsA(isA<StubeProblem>()));
    expect(installed, isEmpty);
    expect(downloads, 0);
    expect(reports, isEmpty);
  });
  test('hidden_remote_keeps_local', () async {
    hidden = true;
    await expectLater(run(), throwsA(isA<StubeProblem>()));
    expect(downloads, 2);
    expect(installed, ['ready']);
    expect(reports, isEmpty);
  });
  test('stop_during_download', () async {
    stop = true;
    await expectLater(run(), throwsStateError);
    expect(installed, ['ready']);
    expect(downloads, 1);
    expect(reports, isEmpty);
  });
  test('different_copy_is_retained', () async {
    changed = true;
    expect((await run()).verified, 0);
    expect(reports, ['conflict']);
  });
  test('mac_mismatch_installs_and_reports_nothing', () async {
    corrupt = true;
    await expectLater(run(), throwsA(isA<StateError>()));
    expect(installed, ['ready']);
    expect(downloads, 1);
    expect(reports, isEmpty);
  });
  test('mismatch_reports_received_digest', () async {
    final client = StubeClient(
      baseUrl: Uri.https('example.org'),
      httpClient: MockClient((_) async => http.Response('bad', 200)),
    );
    final node = FilesNode.parse({
      'id': 'stube:files:file:00000000-0000-4000-8000-000000000003',
      'kind': 'file',
      'name': '3.txt',
      'blake3': digest(utf8.encode('day')),
    }, 'test');
    await expectLater(
      verifiedDownload(client, node),
      throwsA(
        allOf(
          isA<StateError>(),
          isA<DownloadMismatch>()
              .having((e) => e.received, 'received', digest(utf8.encode('bad')))
              .having((e) => e.message, 'message', 'Changed during download'),
        ),
      ),
    );
  });
}
