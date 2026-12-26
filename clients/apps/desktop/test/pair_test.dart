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
  var size = 0;
  var transfers = 0;
  late StubeClient client;
  void Function()? during;
  File draft() => File('${pair.local.path}/Trip.txt');
  setUp(() {
    during = null;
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
          during?.call();
          return http.Response(body, 200);
        }
        return http.Response(
          jsonEncode({
            'items': [
              {
                'id': id,
                'kind': 'file',
                'size': size,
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
  test('window_receives_verified_results', () async {
    final results = <String>[];
    final session = Pair(home, client, owner, progress: results.add);
    await session.start(folder);
    expect(results, contains('Verified "Trip.txt"'));
    expect(session.lastCheck, isNotNull);
    results.clear();
    denied = true;
    await expectLater(session.check(), throwsA(isA<StubeProblem>()));
    expect(results, isEmpty);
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
    await restart.check();
    expect(File('${restart.local.path}/Trip.txt').readAsStringSync(), 'train');
  });
  test('installed_before_crash_reuses_verified_bytes', () async {
    interrupted = true;
    await expectLater(pair.start(folder), throwsStateError);
    interrupted = false;
    File('${pair.local.path}/Trip.txt').writeAsStringSync('train');
    await Pair(home, client, owner).check();
    expect(transfers, 1);
  });
  test('never_adopt_a_destination', () async {
    final state = Directory('${home.path}/.stube-linux')..createSync();
    final occupied = Directory('${home.path}/occupied')..createSync();
    Link('${home.path}/link').createSync(occupied.path);
    for (final name in [
      'occupied',
      'link',
      '../escape',
      '.hidden',
      '',
      'bad/name',
    ]) {
      final next = Pair(state, client, owner);
      await expectLater(next.start(folder, localName: name), throwsStateError);
      expect(next.folder, isNull);
      expect(occupied.listSync(), isEmpty);
      expect(transfers, 0);
    }
  });
  test('replacement_before_install_cannot_receive_bytes', () async {
    final state = Directory('${home.path}/.stube-linux')..createSync();
    final next = Pair(state, client, owner);
    await next.start(folder, localName: 'Holiday');
    final location = next.local;
    location.renameSync('${home.path}/original');
    home.createTempSync().renameSync(location.path);
    expect(
      () =>
          install(location, 'private.txt', [1], staging: state, pairing: next),
      throwsStateError,
    );
    expect(location.listSync(), isEmpty);
  });
  test('replaced_destination_stops_before_transfer', () async {
    final state = Directory('${home.path}/.stube-linux')..createSync();
    final next = Pair(state, client, owner);
    await next.start(folder, localName: 'Holiday');
    expect(next.local.statSync().mode & 63, 0);
    final location = next.local;
    location.renameSync('${home.path}/original');
    home.createTempSync().renameSync(location.path);
    await expectLater(Pair(state, client, owner).check(), throwsStateError);
    expect(transfers, 1);
    expect(location.listSync(), isEmpty);
  });
  test('hidden_folder_creates_no_pairing', () async {
    denied = true;
    final state = Directory('${home.path}/.stube-linux')..createSync();
    await expectLater(
      Pair(state, client, owner).start(folder, localName: 'Holiday'),
      throwsA(isA<StubeProblem>()),
    );
    expect(Directory('${home.path}/Holiday').existsSync(), isFalse);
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

  test('remote_edit_reaches_unchanged_laptop', () async {
    await pair.start(folder);
    body = 'bike';
    await pair.check();
    expect(draft().readAsStringSync(), 'bike');
  });
  test('interrupted_download_preserves_original', () async {
    await pair.start(folder);
    body = 'bike';
    during = () {
      body = 'truncated';
    };
    await expectLater(pair.check(), throwsStateError);
    expect(draft().readAsStringSync(), 'train');
  });
  test('edit_during_download_survives', () async {
    await pair.start(folder);
    body = 'bike';
    during = () {
      draft().writeAsStringSync('car');
    };
    await pair.check();
    expect(draft().readAsStringSync(), 'car');
  });
  test('removed_document_never_deletes_other_copy', () async {
    await pair.start(folder);
    name = 'Moved';
    await pair.check();
    expect(draft().readAsStringSync(), 'train');
    expect(transfers, 1);
  });
  test('revoked_access_stops_reconciliation', () async {
    await pair.start(folder);
    denied = true;
    body = 'private';
    await expectLater(pair.check(), throwsA(isA<StubeProblem>()));
    expect(transfers, 1);
    expect(draft().readAsStringSync(), 'train');
  });

  test('late_write_to_displaced_inode_remains_readable', () async {
    await pair.start(folder);
    final open = draft().openSync(mode: FileMode.append);
    body = 'bike';
    await pair.check();
    open.writeStringSync(' late');
    open.closeSync();
    expect(draft().readAsStringSync(), 'bike');
    expect(
      home
          .listSync(recursive: true)
          .whereType<File>()
          .where((f) => f.path.endsWith('Trip.txt'))
          .map((f) => f.readAsStringSync()),
      contains('train late'),
    );
  });
  test('oversized_remote_edit_pauses_only_that_item', () async {
    await pair.start(folder);
    size = 17000000;
    body = 'large';
    await pair.check();
    expect(transfers, 1);
    expect(draft().readAsStringSync(), 'train');
  });
}
