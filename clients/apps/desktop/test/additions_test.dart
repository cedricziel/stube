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
  var lost = false;
  var denied = false;
  String hash(String s) => digest(utf8.encode(s));
  http.Response json(Object data) => http.Response(
    jsonEncode(data),
    200,
    headers: {'content-type': 'application/json'},
  );
  setUp(() async {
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
}
