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
  late Directory home;
  late StubeClient client;
  late Pair a, b;
  var transfers = 0;
  var lost = false;
  void Function()? during;
  var taken = false;
  var denied = false;
  String hash(String s) => digest(utf8.encode(s));
  http.Response json(Object data) => http.Response(
    jsonEncode(data),
    200,
    headers: {'content-type': 'application/json'},
  );
  setUp(() async {
    during = null;
    taken = false;
    nodes.clear();
    creates.clear();
    lost = false;
    denied = false;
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
        creates.add(request);
        if (taken) {
          return http.Response(
            '{"type":"urn:stube:problem:files:name-conflict"}',
            409,
            headers: {'content-type': 'application/problem+json'},
          );
        }
        final body = jsonDecode(request.body) as Map<String, dynamic>;
        final kind = path.endsWith('/folders') ? 'folder' : 'file';
        if (kind == 'file') expect(body['on_conflict'], 'fail');
        final key = request.headers['idempotency-key']!;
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
            'blake3': body['blob'],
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
}
