import 'dart:convert';
import 'dart:io';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_api/stube_api.dart' show StubeClient;
import 'package:stube_core/stube_core.dart';
import 'package:test/test.dart';

import '../bin/stube.dart';
import 'login_test.dart' show folder;
import 'pair_test.dart' show owner;

void main() {
  final nodes = <String, Map<String, dynamic>>{};
  final creates = <http.Request>[];
  final puts = <http.Request>[];
  final storedCreateRefusals = <String, http.Response>{};
  final appliedPuts = <String, String>{};
  late Directory home;
  late StubeClient client;
  late Pair a, b;
  var transfers = 0;
  var lost = false;
  void Function()? during;
  var taken = false;
  var denied = false;
  var createRefusal = 0;
  var accessRestored = false;
  var locked = false;
  var ambiguous = false;
  String hash(String s) => digest(utf8.encode(s));
  http.Response json(Object data) => http.Response(
    jsonEncode(data),
    200,
    headers: {'content-type': 'application/json'},
  );
  http.Response problem(int status, String type) => http.Response(
    jsonEncode({'type': type, 'title': 'Refused', 'status': status}),
    status,
    headers: {'content-type': 'application/problem+json'},
  );
  setUp(() async {
    during = null;
    taken = false;
    nodes.clear();
    creates.clear();
    puts.clear();
    storedCreateRefusals.clear();
    appliedPuts.clear();
    lost = false;
    denied = false;
    createRefusal = 0;
    accessRestored = false;
    locked = false;
    ambiguous = false;
    home = Directory.systemTemp.createTempSync();
    addTearDown(() => home.deleteSync(recursive: true));
    client = StubeClient(
      baseUrl: Uri.https('home.example'),
      httpClient: MockClient((request) async {
        final path = request.url.path;
        if (path.endsWith('/children')) {
          return json({
            'items': nodes.values
                .where(
                  (n) => path.contains((n['parent'] as String).split(':').last),
                )
                .toList(),
            'next_cursor': null,
          });
        }
        transfers++;
        if (path.endsWith('/check')) {
          final digest =
              (jsonDecode(request.body) as Map<String, dynamic>)['hashes']
                  as List<dynamic>;
          return json({
            'present': [
              {'blake3': digest.single, 'expires_at': '2099-01-02T03:04:05Z'},
            ],
            'absent': <String>[],
          });
        }
        if (path.endsWith('/content')) {
          if (request.method == 'PUT') {
            puts.add(request);
            final key = request.headers['idempotency-key']!;
            final node = nodes.values.singleWhere(
              (n) => path.contains((n['id'] as String).split(':').last),
            );
            if (!appliedPuts.containsKey(key)) {
              if (request.headers['if-match'] !=
                  '"${node['content_version']}"') {
                return problem(412, 'urn:stube:problem:precondition-failed');
              }
              final blob =
                  (jsonDecode(request.body) as Map<String, dynamic>)['blob']
                      as String;
              node['blake3'] = blob;
              node['content_version'] = (node['content_version'] as int) + 1;
              appliedPuts[key] = blob;
            }
            return json(node);
          }
          during?.call();
          expect(request.method, 'GET');
          final node = nodes.values.singleWhere(
            (n) => path.contains((n['id'] as String).split(':').last),
          );
          return http.Response(
            ['a', 'b'].singleWhere((s) => hash(s) == node['blake3']),
            200,
          );
        }
        if (denied) return http.Response('{}', 403);
        if (request.method == 'GET' && path.contains('/nodes/')) {
          final node = nodes.values.singleWhere(
            (n) => path.contains((n['id'] as String).split(':').last),
          );
          return json(node);
        }
        creates.add(request);
        final key = request.headers['idempotency-key']!;
        final storedRefusal = storedCreateRefusals[key];
        if (storedRefusal != null) {
          return http.Response(
            storedRefusal.body,
            storedRefusal.statusCode,
            headers: {...storedRefusal.headers, 'idempotency-replayed': 'true'},
          );
        }
        final body = jsonDecode(request.body) as Map<String, dynamic>;
        final kind = path.endsWith('/folders') ? 'folder' : 'file';
        if (kind == 'file') expect(body['on_conflict'], 'fail');
        if (locked && !accessRestored) {
          return problem(409, 'urn:stube:problem:files:locked');
        }
        if (ambiguous && !accessRestored) {
          return problem(409, 'urn:stube:problem:conflict');
        }
        if (createRefusal != 0 && !accessRestored) {
          final response = problem(
            createRefusal,
            createRefusal == 403
                ? 'urn:stube:problem:forbidden'
                : 'urn:stube:problem:not-found',
          );
          storedCreateRefusals[key] = response;
          return response;
        }
        if (taken) {
          return problem(409, 'urn:stube:problem:files:name-conflict');
        }
        final n = nodes.putIfAbsent(
          key,
          () => {
            'id':
                'stube:files:$kind:00000000-0000-4000-8000-00000000001${nodes.length}',
            'kind': kind,
            'name': body['name'],
            'parent': body['parent'],
            'origin': 'managed',
            'content_version': 1,
            'blake3': body['blake3'] ?? body['blob'],
          },
        );
        if (lost) throw http.ClientException('lost reply');
        return json(n);
      }),
    );
    Future<Pair> laptop(String name) async {
      final pair = Pair(
        Directory('${home.path}/$name')..createSync(),
        client,
        owner,
      );
      await pair.start(folder);
      pair.includeAdditions();
      return pair;
    }

    a = await laptop('a');
    b = await laptop('b');
  });
  File save(Pair pair, String name, String text) =>
      File('${pair.local.path}/$name')
        ..createSync(recursive: true)
        ..writeAsStringSync(text);
  test('offline_nested_creations_converge', () async {
    save(a, 'Plans/a.txt', 'a');
    save(b, 'Plans/b.txt', 'b');
    await a.check();
    await b.check();
    await a.check();
    expect(File('${a.local.path}/Plans/b.txt').readAsStringSync(), 'b');
    expect(File('${b.local.path}/Plans/a.txt').readAsStringSync(), 'a');
    expect(nodes.length, 3);
  });
  test('new_name_conflict_keeps_both', () async {
    save(a, 'same', 'a');
    final local = save(b, 'same', 'b');
    await a.check();
    await b.check();
    expect(local.readAsStringSync(), 'b');
    expect((await b.compare('same')).readAsStringSync(), 'a');
    expect(nodes.length, 1);
  });
  test('denied_create_preserves_local', () async {
    denied = true;
    final file = save(a, 'draft', 'a');
    await expectLater(a.check(), throwsA(isA<StubeProblem>()));
    expect(file.readAsStringSync(), 'a');
    expect(nodes, isEmpty);
  });
  test('lost_create_reuses_request', () async {
    lost = true;
    save(a, 'new', 'a');
    await expectLater(a.check(), throwsA(isA<http.ClientException>()));
    lost = false;
    await Pair(a.home, client, owner).check();
    expect(creates.length, 3);
    expect(
      creates.map((r) => (r.headers['idempotency-key'], r.body)).toSet(),
      hasLength(1),
    );
  });

  test('move_during_download_stops_creation', () async {
    final known = save(a, 'known', 'a');
    await a.check();
    save(b, 'second', 'b');
    await b.check();
    during = () {
      known.renameSync('${a.local.path}/moved');
    };
    await a.check();
    expect(nodes.length, 2);
  });
  test('unsupported_local_descendant_stops_before_transfer', () async {
    save(b, 'remote', 'b');
    await b.check();
    save(a, 'ready', 'a');
    save(a, 'Plans/More/\u0378.txt', 'a');
    transfers = 0;
    await expectLater(a.check(), throwsStateError);
    expect(transfers, 0);
  });
  test('unsafe_unicode_names_are_not_created', () async {
    save(a, 'Cafe\u0301', 'a');
    await a.check();
    expect(creates, isEmpty);
    save(a, 'Straße', 'a');
    save(a, 'STRASSE', 'b');
    await expectLater(a.check(), throwsStateError);
    expect(creates, isEmpty);
  });
  test('create_409_retains_draft', () async {
    final file = save(a, 'late', 'a');
    taken = true;
    await a.check();
    expect(file.readAsStringSync(), 'a');
    expect(
      a.home.listSync().whereType<Directory>().where(
        (d) => d.path.contains('Unsent-'),
      ),
      hasLength(1),
    );
  });
  Map<String, dynamic>? creating() {
    final journal = jsonDecode(
      File('${a.home.path}/pair.json').readAsStringSync(),
    ) as Map<String, dynamic>;
    return journal['creating'] as Map<String, dynamic>?;
  }

  String unquote(String value) => value.substring(1, value.length - 1);

  for (final isFolder in [false, true]) {
    for (final status in [403, 404]) {
      final kind = isFolder ? 'folder' : 'file';
      final code = status == 403 ? 'refused' : 'missing';
      test('${code}_final_${kind}_create_rotates_key_and_stops', () async {
        if (isFolder) {
          Directory('${a.local.path}/draft').createSync();
        } else {
          save(a, 'draft', 'a');
        }
        createRefusal = status;
        await expectLater(
          a.check(),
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
        expect(creates, hasLength(1));
        final quoted = creates.single.headers['idempotency-key']!;
        final saved = creating()!;
        expect(saved['key'], isNot(unquote(quoted)));
        expect(saved['key'], matches(RegExp(r'^[A-Za-z0-9_-]{32}$')));
        expect(saved['path'], 'draft');
        expect(saved['parent'], folder);
        if (isFolder) {
          expect(saved['bytes'], isNull);
          expect(saved['hash'], isNull);
          expect(jsonDecode(creates.single.body), {
            'parent': folder,
            'name': 'draft',
          });
        } else {
          expect(saved['bytes'], base64Encode(utf8.encode('a')));
          expect(saved['hash'], hash('a'));
          expect(jsonDecode(creates.single.body), {
            'parent': folder,
            'name': 'draft',
            'blob': hash('a'),
            'on_conflict': 'fail',
          });
        }
        expect(nodes, isEmpty);
      });
    }
  }

  test('restored_access_create_publishes_once_with_fresh_key', () async {
    save(a, 'new', 'a');
    createRefusal = 404;
    await expectLater(a.check(), throwsA(isA<StubeProblem>()));
    expect(creates, hasLength(1));
    final oldKey = unquote(creates.single.headers['idempotency-key']!);
    final originalBody = creates.single.body;
    final saved = creating()!;
    final rotated = saved['key'] as String;
    expect(rotated, isNot(oldKey));
    expect(saved['bytes'], base64Encode(utf8.encode('a')));
    expect(saved['hash'], hash('a'));

    save(a, 'new', 'b');
    accessRestored = true;
    final restart = Pair(a.home, client, owner);
    await restart.check();
    expect(creates, hasLength(2));
    expect(creates[1].headers['idempotency-key'], '"$rotated"');
    expect(creates[1].body, originalBody);
    expect(nodes, hasLength(1));
    expect(nodes.values.single['name'], 'new');
    expect(nodes.values.single['blake3'], hash('a'));
    expect(nodes.values.single['content_version'], 1);
    expect(creating(), isNull);
    expect(File('${a.local.path}/new').readAsStringSync(), 'b');

    await restart.check();
    expect(nodes, hasLength(1));
    expect(puts, hasLength(1));
    expect(puts.single.headers['if-match'], '"1"');
    expect(puts.single.headers['idempotency-key'], isNot('"$rotated"'));
    expect(puts.single.body, jsonEncode({'blob': hash('b')}));
    expect(nodes.values.single['blake3'], hash('b'));
    expect(nodes.values.single['content_version'], 2);
    expect(File('${a.local.path}/new').readAsStringSync(), 'b');

    await restart.check();
    expect(puts, hasLength(1));
    expect(nodes, hasLength(1));
  });

  test('locked_final_create_rotates_key_but_ambiguous_409_keeps_key', () async {
    save(a, 'locked', 'a');
    locked = true;
    await a.check();
    expect(creates, hasLength(2));
    final lockedQuoted = creates.first.headers['idempotency-key']!;
    expect(creates[1].headers['idempotency-key'], lockedQuoted);
    final afterLocked = creating()!;
    expect(afterLocked['key'], isNot(unquote(lockedQuoted)));
    expect(afterLocked['bytes'], base64Encode(utf8.encode('a')));
    expect(afterLocked['hash'], hash('a'));
    expect(afterLocked['parent'], folder);
    expect(nodes, isEmpty);
    final rotated = afterLocked['key'] as String;

    locked = false;
    await a.check();
    expect(creates, hasLength(3));
    expect(creates[2].headers['idempotency-key'], '"$rotated"');
    expect(creates[2].body, creates.first.body);
    expect(nodes, hasLength(1));
    expect(creating(), isNull);

    save(a, 'ambiguous', 'a');
    ambiguous = true;
    await a.check();
    expect(creates, hasLength(5));
    final ambiguousQuoted = creates[3].headers['idempotency-key']!;
    expect(creates[4].headers['idempotency-key'], ambiguousQuoted);
    final ambiguousPending = creating()!;
    expect(ambiguousPending['key'], unquote(ambiguousQuoted));
    expect(ambiguousPending['bytes'], base64Encode(utf8.encode('a')));
    expect(ambiguousPending['path'], 'ambiguous');
    expect(nodes, hasLength(1));

    ambiguous = false;
    await a.check();
    expect(creates, hasLength(6));
    expect(creates[5].headers['idempotency-key'], ambiguousQuoted);
    expect(nodes, hasLength(2));
    expect(creating(), isNull);
  });
}
