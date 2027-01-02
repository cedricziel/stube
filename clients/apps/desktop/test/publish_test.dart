import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_api/stube_api.dart' show StubeClient, StubeProblem;
import 'package:test/test.dart';

import '../bin/stube.dart';
import 'login_test.dart' show folder;
import 'pair_test.dart' show id, owner;

final class _StallingTransport extends http.BaseClient {
  _StallingTransport(this._inner, this._stalled);
  final http.Client _inner;
  final bool Function() _stalled;
  final _sources = <StreamController<List<int>>>[];

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) {
    if (_stalled() && request.url.path.endsWith('/content')) {
      final source = StreamController<List<int>>()..add(utf8.encode('bi'));
      _sources.add(source);
      return Future.value(http.StreamedResponse(source.stream, 200));
    }
    return _inner.send(request);
  }

  @override
  void close() {
    for (final source in _sources) {
      if (!source.isClosed) unawaited(source.close());
    }
  }
}

void main() {
  late Directory home;
  late StubeClient client;
  late Pair pair;
  late File draft;
  final requests = <http.Request>[];
  final versions = <String, String>{};
  var lost = false;
  int? refusal;
  var checks = 0;
  var second = false;
  var limited = false;
  var busy = false;
  var rateLimited = false;
  var handshake = false;
  var race = false;
  var stallUpload = false;
  var stallDownload = false;
  var putRefusal = 0;
  var accessRestored = false;
  var locked = false;
  String? full;
  final storedPutRefusals = <String, http.Response>{};
  var version = 1;
  var body = 'train';
  String hash(String content) => digest(utf8.encode(content));
  http.Response problem(int status, String type) => http.Response(
    jsonEncode({'type': type, 'title': 'Refused', 'status': status}),
    status,
    headers: {'content-type': 'application/problem+json'},
  );
  Map<String, Object> node() => {
    'id': id,
    'parent': folder,
    'kind': 'file',
    'name': 'Trip.txt',
    'origin': 'managed',
    'version': 78,
    'content_version': version,
    'blake3': hash(body),
  };
  http.Response json(Object value) => http.Response(
    jsonEncode(value),
    200,
    headers: {'content-type': 'application/json'},
  );
  setUp(() async {
    home = Directory.systemTemp.createTempSync();
    addTearDown(() => home.deleteSync(recursive: true));
    requests.clear();
    versions.clear();
    version = 1;
    lost = false;
    checks = 0;
    refusal = null;
    second = false;
    busy = rateLimited = handshake = race = false;
    stallUpload = stallDownload = false;
    putRefusal = 0;
    accessRestored = false;
    locked = false;
    full = null;
    storedPutRefusals.clear();
    body = 'train';
    final hold = Completer<void>();
    addTearDown(() {
      if (!hold.isCompleted) hold.complete();
    });
    final stalled = _StallingTransport(
      MockClient((request) async {
        if (handshake) {
          throw const HandshakeException(
            'Connection terminated during handshake',
          );
        }
        if (limited) return http.Response('{}', 429);
        if (request.url.path.endsWith('/check')) {
          checks++;
          if (refusal != null) return http.Response('{}', refusal!);
          if (rateLimited) return http.Response('{}', 429);
          return json({
            'present': [
              for (final s in ['bus', 'plane'])
                {'blake3': hash(s), 'expires_at': '2099-01-02T03:04:05Z'},
            ].where((e) => request.body.contains(e['blake3']!)).toList(),
            'absent': <String>[],
          });
        }
        if (full != null && request.url.path.endsWith('/uploads')) {
          return http.Response(
            jsonEncode({
              'type': 'urn:stube:problem:insufficient-storage',
              'title': 'Insufficient storage',
              'status': 507,
              'scope': full,
            }),
            507,
            headers: {'content-type': 'application/problem+json'},
          );
        }
        if (request.method == 'PUT') {
          requests.add(request);
          final key = request.headers['idempotency-key']!;
          final storedRefusal = storedPutRefusals[key];
          if (storedRefusal != null) {
            return http.Response(
              storedRefusal.body,
              storedRefusal.statusCode,
              headers: {
                ...storedRefusal.headers,
                'idempotency-replayed': 'true',
              },
            );
          }
          if (locked && !accessRestored) {
            return problem(409, 'urn:stube:problem:files:locked');
          }
          if (putRefusal != 0 && !accessRestored) {
            final response = problem(
              putRefusal,
              putRefusal == 403
                  ? 'urn:stube:problem:forbidden'
                  : 'urn:stube:problem:not-found',
            );
            storedPutRefusals[key] = response;
            return response;
          }
          if (busy) return http.Response('{}', 409);
          if (race) {
            draft.writeAsStringSync('plane');
            body = 'bike';
            version++;
            return http.Response('{}', 412);
          }
          if (!versions.containsKey(key)) {
            if (request.headers['if-match'] != '"$version"') {
              return http.Response('{}', 412);
            }
            body = [
              'bus',
              'plane',
            ].singleWhere((s) => request.body.contains(hash(s)));
            version++;
            versions[key] = body;
          }
          if (stallUpload) await hold.future;
          if (lost) throw http.ClientException('lost');
          return json(node());
        }
        if (request.url.path.endsWith('/content')) {
          return http.Response(body, 200);
        }
        if (request.url.path.contains('/nodes/')) return json(node());
        return json({
          'items': [
            node(),
            if (second)
              {
                ...node(),
                'id': '${id.substring(0, id.length - 1)}9',
                'name': 'Map.txt',
              },
          ],
          'next_cursor': null,
        });
      }),
      () => stallDownload,
    );
    addTearDown(stalled.close);
    client = StubeClient(
      baseUrl: Uri.https('home.example'),
      httpClient: BoundClient(
        stalled,
        () async => ('token', 'home'),
        'home',
        stall: const Duration(milliseconds: 300),
      ),
    );
    pair = Pair(home, client, owner);
    await pair.start(folder);
    draft = File('${pair.local.path}/Trip.txt')..writeAsStringSync('bus');
  });
  Map<String, dynamic>? pending() {
    final journal = jsonDecode(
      File('${home.path}/pair.json').readAsStringSync(),
    ) as Map<String, dynamic>;
    return ((journal['entries'] as Map<String, dynamic>)['Trip.txt']
            as Map<String, dynamic>)['pending']
        as Map<String, dynamic>?;
  }

  String unquote(String value) => value.substring(1, value.length - 1);

  for (final (scope, said) in [
    (
      'account',
      'Your storage is full. Delete files for good or ask a household admin '
          'for more space.',
    ),
    (
      'household',
      "This household's storage is full. Ask a household admin for more "
          'space.',
    ),
    (
      'instance',
      'The server is out of space. Ask whoever runs it to make room.',
    ),
  ]) {
    test('full_storage_says_which_and_keeps_the_edit_$scope', () async {
      full = scope;
      draft.writeAsStringSync('ship');
      final notices = <String>[];
      await pair.check(report: notices.add);
      expect(
        notices.single,
        'Upload pending. $said It stays on this computer. "Trip.txt"',
      );
      expect(draft.readAsStringSync(), 'ship');
      expect(pending()!['bytes'], base64Encode(utf8.encode('ship')));
      expect(
        spaceWords(
          StubeProblem(
            type: 'urn:stube:problem:insufficient-storage',
            title: 'Insufficient storage',
            status: 507,
            extensions: {'scope': scope},
          ),
        ),
        said,
      );
    });
  }

  for (final status in [403, 404]) {
    test(
      status == 403
          ? 'refused_final_put_rotates_key_and_stops'
          : 'missing_final_put_rotates_key_and_stops',
      () async {
        putRefusal = status;
        await expectLater(
          pair.check(),
          throwsA(
            isA<StubeProblem>()
                .having((e) => e.status, 'status', status)
                .having(
                  (e) => e.type,
                  'type',
                  status == 403
                      ? 'urn:stube:problem:forbidden'
                      : 'urn:stube:problem:not-found',
                ),
          ),
        );
        expect(requests, hasLength(1));
        final quoted = requests.single.headers['idempotency-key']!;
        final saved = pending()!;
        expect(saved['key'], isNot(unquote(quoted)));
        expect(saved['key'], matches(RegExp(r'^[A-Za-z0-9_-]{32}$')));
        expect(saved['bytes'], base64Encode(utf8.encode('bus')));
        expect(saved['body'], jsonEncode({'blob': hash('bus')}));
        expect(saved['match'], '"1"');
        expect(requests.single.headers['if-match'], '"1"');
        expect(draft.readAsStringSync(), 'bus');
        expect(version, 1);
        expect(body, 'train');
        expect(versions, isEmpty);
      },
    );
  }

  test('restored_access_publishes_once_with_fresh_key', () async {
    putRefusal = 404;
    await expectLater(pair.check(), throwsA(isA<StubeProblem>()));
    expect(requests, hasLength(1));
    final oldKey = unquote(requests.single.headers['idempotency-key']!);
    final saved = pending()!;
    final rotated = saved['key'] as String;
    expect(rotated, isNot(oldKey));
    expect(saved['bytes'], base64Encode(utf8.encode('bus')));
    expect(saved['body'], jsonEncode({'blob': hash('bus')}));
    expect(saved['match'], '"1"');

    draft.writeAsStringSync('plane');
    accessRestored = true;
    final restart = Pair(home, client, owner);
    await restart.check();
    expect(requests, hasLength(2));
    expect(requests[1].headers['idempotency-key'], '"$rotated"');
    expect(requests[1].headers['if-match'], '"1"');
    expect(requests[1].body, requests.first.body);
    expect(version, 2);
    expect(body, 'bus');
    expect(versions, hasLength(1));
    expect(pending(), isNull);
    expect(draft.readAsStringSync(), 'plane');

    await restart.check();
    expect(requests, hasLength(3));
    expect(requests[2].headers['if-match'], '"2"');
    expect(
      requests.map((r) => r.headers['idempotency-key']).toSet(),
      hasLength(3),
    );
    expect(version, 3);
    expect(body, 'plane');
    expect(versions, hasLength(2));
    expect(pending(), isNull);

    await restart.check();
    expect(requests, hasLength(3));
    expect(version, 3);
    expect(body, 'plane');
  });

  test('locked_final_put_rotates_key_but_ambiguous_409_keeps_key', () async {
    locked = true;
    await pair.check();
    expect(requests, hasLength(2));
    final lockedQuoted = requests.first.headers['idempotency-key']!;
    expect(requests[1].headers['idempotency-key'], lockedQuoted);
    final afterLocked = pending()!;
    expect(afterLocked['key'], isNot(unquote(lockedQuoted)));
    expect(afterLocked['bytes'], base64Encode(utf8.encode('bus')));
    expect(afterLocked['body'], jsonEncode({'blob': hash('bus')}));
    expect(afterLocked['match'], '"1"');
    expect(version, 1);
    expect(body, 'train');
    final rotated = afterLocked['key'] as String;

    locked = false;
    await pair.check();
    expect(requests, hasLength(3));
    expect(requests[2].headers['idempotency-key'], '"$rotated"');
    expect(requests[2].headers['if-match'], '"1"');
    expect(version, 2);
    expect(body, 'bus');
    expect(pending(), isNull);

    draft.writeAsStringSync('plane');
    busy = true;
    await pair.check();
    expect(requests, hasLength(5));
    final ambiguousQuoted = requests[3].headers['idempotency-key']!;
    expect(requests[4].headers['idempotency-key'], ambiguousQuoted);
    final ambiguous = pending()!;
    expect(ambiguous['key'], unquote(ambiguousQuoted));
    expect(ambiguous['bytes'], base64Encode(utf8.encode('plane')));
    expect(ambiguous['match'], '"2"');
    expect(version, 2);
    expect(body, 'bus');

    busy = false;
    await pair.check();
    expect(requests, hasLength(6));
    expect(requests[5].headers['idempotency-key'], ambiguousQuoted);
    expect(requests[5].headers['if-match'], '"2"');
    expect(version, 3);
    expect(body, 'plane');
    expect(pending(), isNull);
  });
  for (final status in [403, 404]) {
    test(
      status == 403
          ? 'forbidden_upload_stops_the_pass'
          : 'missing_upload_stops_the_pass',
      () async {
        second = true;
        Pair.disconnect(home);
        pair = Pair(home, client, owner);
        await pair.start(folder);
        for (final name in ['Trip.txt', 'Map.txt']) {
          File('${pair.local.path}/$name').writeAsStringSync('bus');
        }
        refusal = status;
        await expectLater(pair.check(), throwsA(isA<SignedOut>()));
        expect(checks, 1);
        expect(requests, isEmpty);
      },
    );
  }
  test('disconnect_retains_superseded_upload', () async {
    lost = true;
    await expectLater(pair.check(), throwsA(isA<http.ClientException>()));
    draft.writeAsStringSync('plane');
    final before = requests.length;
    Pair.disconnect(home);
    expect(draft.readAsStringSync(), 'plane');
    final saved = home
        .listSync()
        .whereType<Directory>()
        .where((d) => d.path.contains('/Unsent-'))
        .single;
    expect(File('${saved.path}/Trip.txt').readAsStringSync(), 'bus');
    expect(Pair(home, client, owner).folder, isNull);
    expect(requests, hasLength(before));
  });
  test('replacement_checks_content_version_after_metadata_change', () async {
    await pair.check();
    expect(requests.single.headers['if-match'], '"1"');
    expect(body, 'bus');
  });
  for (final reedit in [false, true]) {
    test(
      reedit
          ? 'restart_replays_original_bytes_after_local_reedit'
          : 'restart_publishes_offline_edit_once_after_lost_reply',
      () async {
        lost = true;
        await expectLater(pair.check(), throwsA(isA<http.ClientException>()));
        if (reedit) draft.writeAsStringSync('plane');
        lost = false;
        final restart = Pair(home, client, owner);
        await restart.check();
        expect(requests.length, 3);
        expect(
          requests
              .map(
                (r) => (
                  r.headers['idempotency-key'],
                  r.headers['if-match'],
                  r.body,
                ),
              )
              .toSet(),
          hasLength(1),
        );
        expect(version, 2);
        await restart.check();
        expect(body, reedit ? 'plane' : 'bus');
        expect(version, reedit ? 3 : 2);
      },
    );
  }

  test('concurrent_edits_keep_both_drafts', () async {
    body = 'bike';
    version++;
    final notices = <String>[];
    await pair.check(report: notices.add);
    expect(notices.single, contains('Stop and run compare'));
    expect(requests, isEmpty);
    final other = await pair.compare('Trip.txt');
    expect(other.readAsStringSync(), 'bike');
    expect(draft.readAsStringSync(), 'bus');
    await Pair(home, client, owner).confirm('Trip.txt');
    expect(requests.single.headers['if-match'], '"2"');
    expect(body, 'bus');
    expect(other.readAsStringSync(), 'bike');
  });
  test('late_remote_edit_reopens_conflict', () async {
    body = 'bike';
    version++;
    await pair.compare('Trip.txt');
    body = 'ship';
    version++;
    await expectLater(pair.confirm('Trip.txt'), throwsStateError);
    expect(requests, isEmpty);
    expect(draft.readAsStringSync(), 'bus');
    expect(body, 'ship');
  });
  test('rejection_retains_inflight_draft', () async {
    race = true;
    await pair.check();
    expect(draft.readAsStringSync(), 'plane');
    expect(body, 'bike');
    expect(
      home
          .listSync(recursive: true)
          .whereType<File>()
          .where((f) => f.path.endsWith('Trip.txt'))
          .map((f) => f.readAsStringSync()),
      contains('bus'),
    );
  });
  test('busy_replay_waits', () async {
    lost = true;
    await expectLater(pair.check(), throwsA(isA<http.ClientException>()));
    lost = false;
    checks = 0;
    refusal = null;
    second = false;
    busy = true;
    await pair.check();
    busy = false;
    await pair.check();
    expect(
      requests.map((r) => r.headers['idempotency-key']).toSet(),
      hasLength(1),
    );
    expect(version, 2);
  });
  test('rate_limit_keeps_session', () async {
    rateLimited = true;
    await pair.check();
    rateLimited = false;
    await pair.check();
    expect(body, 'bus');
  });

  test('watcher_retries_limited_listing', () async {
    limited = true;
    await watchOnce(pair);
    expect(requests, isEmpty);
    limited = false;
    await watchOnce(pair);
    expect(body, 'bus');
  });

  test('stalled_publish_keeps_pending_and_reuses_key', () async {
    stallUpload = true;
    await watchOnce(pair);
    expect(requests, hasLength(1));
    expect(version, 2);
    expect(body, 'bus');
    final quoted = requests.single.headers['idempotency-key']!;
    final key = quoted.substring(1, quoted.length - 1);
    Map<String, dynamic> pending() {
      final journal = jsonDecode(
        File('${home.path}/pair.json').readAsStringSync(),
      ) as Map<String, dynamic>;
      return ((journal['entries'] as Map<String, dynamic>)['Trip.txt']
              as Map<String, dynamic>)['pending']
          as Map<String, dynamic>;
    }

    final saved = pending();
    expect(
      [saved['key'], saved['bytes'], saved['match']],
      [key, base64Encode(utf8.encode('bus')), '"1"'],
    );
    expect(draft.readAsStringSync(), 'bus');
    stallUpload = false;
    await watchOnce(pair);
    expect(requests, hasLength(2));
    expect(requests.map((r) => r.headers['idempotency-key']).toSet(), {quoted});
    expect(version, 2);
    final done = jsonDecode(
      File('${home.path}/pair.json').readAsStringSync(),
    ) as Map<String, dynamic>;
    expect(
      ((done['entries'] as Map<String, dynamic>)['Trip.txt']
          as Map<String, dynamic>)['pending'],
      isNull,
    );
  }, timeout: const Timeout(Duration(seconds: 5)));

  test('stalled_download_installs_nothing', () async {
    draft.writeAsStringSync('train');
    body = 'bike';
    version++;
    stallDownload = true;
    await watchOnce(pair);
    expect(draft.readAsStringSync(), 'train');
    stallDownload = false;
    await watchOnce(pair);
    expect(draft.readAsStringSync(), 'bike');
  }, timeout: const Timeout(Duration(seconds: 5)));

  test('command_retries_handshake_and_reuses_pending_upload', () async {
    lost = true;
    await expectLater(pair.check(), throwsA(isA<http.ClientException>()));
    lost = false;
    Map<String, dynamic> pending() {
      final journal = jsonDecode(
        File('${home.path}/pair.json').readAsStringSync(),
      ) as Map<String, dynamic>;
      return ((journal['entries'] as Map<String, dynamic>)['Trip.txt']
              as Map<String, dynamic>)['pending']
          as Map<String, dynamic>;
    }

    final key = pending()['key'] as String;
    final bytes = pending()['bytes'] as String;
    handshake = true;
    await watchOnce(pair);
    expect(pending()['key'], key);
    expect(pending()['bytes'], bytes);
    expect(draft.readAsStringSync(), 'bus');
    handshake = false;
    await watchOnce(pair);
    expect(
      requests.map((r) => r.headers['idempotency-key']).toSet(),
      hasLength(1),
    );
    expect(version, 2);
    expect(body, 'bus');
    final done = jsonDecode(
      File('${home.path}/pair.json').readAsStringSync(),
    ) as Map<String, dynamic>;
    expect(
      ((done['entries'] as Map<String, dynamic>)['Trip.txt']
          as Map<String, dynamic>)['pending'],
      isNull,
    );
  });
}
