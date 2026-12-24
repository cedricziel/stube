import 'dart:convert';
import 'dart:io';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_api/stube_api.dart' show StubeClient;
import 'package:stube_core/stube_core.dart';
import 'package:test/test.dart';

import '../bin/stube.dart';
import 'login_test.dart' show folder;

final id = folder.replaceFirst('folder', 'file');
const owner = ['https://home.example', 'account', 'household'];
void main() {
  late Directory home;
  late Pair pair;
  var denied = false;
  var interrupted = false;
  var body = 'train';
  var name = 'Trip.txt';
  var transfers = 0;
  late StubeClient client;
  setUp(() {
    home = Directory.systemTemp.createTempSync();
    addTearDown(() => home.deleteSync(recursive: true));
    denied = false;
    name = 'Trip.txt';
    body = 'train';
    transfers = 0;
    client = StubeClient(
      baseUrl: Uri.https('home.example'),
      httpClient: MockClient((request) async {
        if (denied) return http.Response('{}', 404);
        if (request.url.path.endsWith('/content')) {
          transfers++;
          if (interrupted) return http.Response('bad', 200);
          return http.Response(body, 200);
        }
        return http.Response(
          jsonEncode({
            'items': [
              {
                'id': id,
                'kind': 'file',
                'origin': 'managed',
                'name': name,
                'blake3': digest(utf8.encode(body)),
                'parent': folder,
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
  });
  test('pair_home_folder_opens_itinerary_offline', () async {
    await pair.start(folder);
    denied = true;
    expect(File('${pair.local.path}/Trip.txt').readAsStringSync(), 'train');
    expect(Pair(home, client, owner).folder, folder);
    expect(() => Pair(home, client, [...owner, 'another']), throwsStateError);
  });
  test('interrupted_setup_resumes', () async {
    interrupted = true;
    await expectLater(pair.start(folder), throwsStateError);
    interrupted = false;
    final restart = Pair(home, client, owner);
    await restart.resume();
    expect(File('${restart.local.path}/Trip.txt').readAsStringSync(), 'train');
  });
  test('installed_before_crash_reuses_verified_bytes', () async {
    interrupted = true;
    await expectLater(pair.start(folder), throwsStateError);
    interrupted = false;
    File('${pair.local.path}/Trip.txt').writeAsStringSync('train');
    await Pair(home, client, owner).resume();
    expect(transfers, 1);
  });
  test('hidden_folder_creates_no_pairing', () async {
    denied = true;
    await expectLater(pair.start(folder), throwsA(isA<StubeProblem>()));
    expect(Pair(home, client, owner).folder, isNull);
  });
  test('disconnect_keeps_drafts_and_stops_transfers', () async {
    await pair.start(folder);
    final draft = File('${pair.local.path}/Trip.txt')
      ..writeAsStringSync('draft');
    Pair.disconnect(home);
    expect(Pair(home, client, owner).folder, isNull);
    expect(draft.readAsStringSync(), 'draft');
    expect(transfers, 1);
  });
  test('unsafe_names_and_links_stay_outside_pairing', () async {
    name = '../escape';
    await pair.start(folder);
    expect(transfers, 0);
    expect(safeName('..'), isFalse);
    final link = Link('${pair.local.path}/Trip.txt')
      ..createSync('${home.path}/victim');
    expect(() => install(pair.local, 'Trip.txt', [1]), throwsStateError);
    expect(link.existsSync(), isTrue);
    expect(File('${home.path}/victim').existsSync(), isFalse);
  });
}
