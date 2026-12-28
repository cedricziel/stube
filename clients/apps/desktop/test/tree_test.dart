import 'dart:convert';
import 'dart:io';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_api/stube_api.dart' show StubeClient;
import 'package:stube_core/stube_core.dart';
import 'package:test/test.dart';

import '../bin/stube.dart';
import 'login_test.dart' show folder;
import 'pair_test.dart' show id, owner;

const sub = 'stube:files:folder:00000000-0000-4000-8000-000000000003';
void main() {
  late Directory home;
  late Pair pair;
  var denied = false;
  var name = 'Trip.txt';
  var downloads = 0;
  setUp(() async {
    denied = false;
    downloads = 0;
    name = 'Trip.txt';
    home = Directory.systemTemp.createTempSync();
    addTearDown(() => home.deleteSync(recursive: true));
    final client = StubeClient(
      baseUrl: Uri.https('home.example'),
      httpClient: MockClient((request) async {
        if (request.url.path.endsWith('/check')) {
          return http.Response('{}', 429);
        }
        if (request.url.path.endsWith('/content')) {
          downloads++;
          return http.Response('train', 200);
        }
        final nested = request.url.path.contains(sub.split(':').last);
        if (nested && denied) return http.Response('{}', 404);
        return http.Response(
          jsonEncode({
            'items': [
              if (!nested)
                {
                  'kind': 'folder',
                  'name': 'Plans',
                  'parent': folder,
                  'id': sub,
                  'origin': 'managed',
                }
              else
                {
                  'kind': 'file',
                  'name': name,
                  'id': id,
                  'parent': sub,
                  'origin': 'managed',
                  'blake3': digest(utf8.encode('train')),
                  'content_version': 1,
                },
            ],
            'next_cursor': null,
          }),
          200,
          headers: {'content-type': 'application/json'},
        );
      }),
    );
    pair = Pair(home, client, owner);
    await pair.start(folder);
  });
  test('nested_download_requires_opt_in', () async {
    await pair.check();
    expect(downloads, 0);
    pair.includeTree();
    await pair.check();
    expect(
      File('${pair.local.path}/Plans/Trip.txt').readAsStringSync(),
      'train',
    );
    expect((await pair.compare('Plans/Trip.txt')).readAsStringSync(), 'train');
  });
  test('linked_ancestor_never_receives_download', () async {
    Link('${pair.local.path}/Plans').createSync(home.path);
    pair.includeTree();
    await pair.check();
    expect(downloads, 0);
    expect(File('${home.path}/Trip.txt').existsSync(), isFalse);
  });
  test('missing_known_path_pauses_discovery', () async {
    pair.includeTree();
    await pair.check();
    name = 'Moved.txt';
    await pair.check();
    expect(downloads, 1);
    expect(
      File('${pair.local.path}/Plans/Trip.txt').readAsStringSync(),
      'train',
    );
  });
  test('denied_subfolder_stops_before_transfer', () async {
    denied = true;
    pair.includeTree();
    await expectLater(pair.check(), throwsA(isA<StubeProblem>()));
    expect(downloads, 0);
  });

  test('moved_conflict_stays_missing', () async {
    final file = File('${pair.local.path}/Plans/Trip.txt')
      ..createSync(recursive: true)
      ..writeAsStringSync('local');
    pair.includeTree();
    await pair.check();
    await pair.compare('Plans/Trip.txt');
    expect(await pair.confirm('Plans/Trip.txt'), 'Upload pending');
    file.renameSync('${pair.local.path}/Moved.txt');
    await pair.check();
    expect(downloads, 1);
    expect(file.existsSync(), isFalse);
  });
  test('local_only_is_reported', () async {
    File('${pair.local.path}/local.txt').writeAsStringSync('mine');
    pair.includeTree();
    final notices = <String>[];
    await pair.check(report: notices.add);
    expect(notices.single, contains('local.txt'));
  });

  test('ambiguous_siblings_stop_before_download', () async {
    File('${pair.local.path}/Plans/trip.txt')
      ..createSync(recursive: true)
      ..writeAsStringSync('private');
    pair.includeTree();
    await expectLater(pair.check(), throwsStateError);
    expect(downloads, 0);
    expect(File('${pair.local.path}/Plans/Trip.txt').existsSync(), isFalse);
  });

  test('unsupported_unicode_stops_before_transfer', () async {
    name = '\u0378.txt';
    pair.includeTree();
    await expectLater(pair.check(), throwsStateError);
    expect(downloads, 0);
  });
}
