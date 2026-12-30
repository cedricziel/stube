import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_api/stube_api.dart' show StubeClient;
import 'package:stube_desktop/main.dart';
import 'package:stube_desktop/stube.dart';

import 'login_test.dart' show folder, root;

void main() {
  late Directory home;
  late http.Client transport;
  var denied = false;
  var calls = 0;
  var current = 'household';
  var cancelled = false;
  var body = 'train';
  var version = 1;
  var writes = 0;
  var cut = false;
  var allowUpload = false;
  final putKeys = <String>[];
  final replacedKeys = <String>{};

  setUp(() {
    final laptop = Directory.systemTemp.createTempSync();
    addTearDown(() => laptop.deleteSync(recursive: true));
    home = Directory('${laptop.path}/.stube-linux')..createSync();
    denied = false;
    current = 'household';
    cancelled = false;
    calls = 0;
    body = 'train';
    version = 1;
    writes = 0;
    cut = false;
    allowUpload = false;
    putKeys.clear();
    replacedKeys.clear();
    Map<String, Object?> fileNode() => {
      'id': folder.replaceFirst('folder', 'file'),
      'parent': folder,
      'kind': 'file',
      'name': 'Trip.txt',
      'origin': 'managed',
      'version': 10,
      'blake3': digest(utf8.encode(body)),
      'content_version': version,
    };
    http.Response json(Object value) => http.Response(
      jsonEncode(value),
      200,
      headers: {'content-type': 'application/json'},
    );
    transport = MockClient((request) async {
      calls++;
      expect(request.followRedirects, isFalse);
      expect(request.headers['Authorization'], 'Bearer synthetic');
      if (cut) {
        throw const HandshakeException(
          'Connection terminated during handshake',
        );
      }
      if (denied) return http.Response('{}', 403);
      if (request.method != 'GET') writes++;
      final path = request.url.path;
      if (path.endsWith('/blobs/check')) {
        if (!allowUpload) return http.Response('{}', 429);
        final asked = jsonDecode(request.body) as Map<String, dynamic>;
        final hashes = (asked['hashes'] as List<dynamic>).cast<String>();
        return json({
          'present': [
            for (final hash in hashes)
              {'blake3': hash, 'expires_at': '2099-01-02T03:04:05Z'},
          ],
          'absent': <String>[],
        });
      }
      if (path.endsWith('/content')) {
        if (request.method == 'PUT') {
          final key = request.headers['idempotency-key']!.replaceAll('"', '');
          putKeys.add(key);
          if (!replacedKeys.contains(key)) {
            if (request.headers['if-match'] != '"$version"') {
              return http.Response('{}', 412);
            }
            replacedKeys.add(key);
            body = 'bus';
            version++;
          }
          return json(fileNode());
        }
        return http.Response(body, 200);
      }
      if (path.contains('/nodes/')) return json(fileNode());
      final listingHome = path.contains(root.split(':').last);
      return json({
        'items': [
          if (path.endsWith('/spaces'))
            {'kind': 'home', 'root': root}
          else if (listingHome)
            {
              'id': folder,
              'parent': root,
              'kind': 'folder',
              'name': 'Trip',
              'origin': 'managed',
            }
          else
            fileNode(),
        ],
        'next_cursor': null,
      });
    });
  });

  Future<void> connect(WidgetTester tester) async {
    await tester.pumpWidget(
      SyncApp(
        home,
        transport,
        login: (address, http, dir, {progress}) async {
          if (cancelled) throw SignedOut();
          final client = StubeClient(
            baseUrl: Uri.parse(address),
            httpClient: BoundClient(
              http,
              () async => ('synthetic', current),
              current,
            ),
          );
          return Pair(dir, client, [
            address,
            'member',
            current,
          ], progress: progress);
        },
      ),
    );
    await tester.enterText(find.byType(TextField), 'https://home.example');
    await tester.tap(find.text('Sign in'));
    await tester.pumpAndSettle();
  }

  Future<void> pair(WidgetTester tester) async {
    await connect(tester);
    await tester.tap(find.text('Trip'));
    await tester.pumpAndSettle();
    expect(home.listSync(), isEmpty);
    await tester.enterText(find.byType(TextField), 'Itinerary');
    await tester.pumpAndSettle();
    await tester.tap(find.text('Pair folder'));
    await tester.pumpAndSettle();
    expect(find.textContaining('Verified'), findsOneWidget);
    expect(find.text('Open local folder'), findsOneWidget);
    expect(
      File('${home.parent.path}/Itinerary/Trip.txt').readAsStringSync(),
      'train',
    );
    expect(
      File('${home.path}/pair.json').readAsStringSync(),
      isNot(contains('synthetic')),
    );
  }

  Future<File> conflict(WidgetTester tester) async {
    await pair(tester);
    final draft = File('${home.parent.path}/Itinerary/Trip.txt')
      ..writeAsStringSync('bus');
    body = 'bike';
    version++;
    await tester.tap(find.text('Check now'));
    await tester.pumpAndSettle();
    expect(find.text('Save Files copy of Trip.txt'), findsOneWidget);
    return draft;
  }

  testWidgets('save_other_copy_and_review_again_after_race', (tester) async {
    final draft = await conflict(tester);
    await tester.tap(find.text('Save Files copy of Trip.txt'));
    await tester.pumpAndSettle();
    final other = home
        .listSync(recursive: true)
        .whereType<File>()
        .singleWhere((f) => f.path.endsWith('/Trip.txt'));
    expect(other.readAsStringSync(), 'bike');
    expect(draft.readAsStringSync(), 'bus');
    body = 'ship';
    version++;
    await tester.tap(find.text('Publish my local copy'));
    await tester.pumpAndSettle();
    expect(writes, 0);
    expect(find.text('Save Files copy of Trip.txt'), findsOneWidget);
    expect(other.readAsStringSync(), 'bike');
    expect(draft.readAsStringSync(), 'bus');
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('pending_publication_hides_compare', (tester) async {
    await conflict(tester);
    await tester.tap(find.text('Save Files copy of Trip.txt'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Publish my local copy'));
    await tester.pumpAndSettle();
    expect(find.textContaining('Upload pending'), findsOneWidget);
    expect(find.text('Save Files copy of Trip.txt'), findsNothing);
    final before = calls;
    await tester.pump(const Duration(seconds: 31));
    await tester.pumpAndSettle();
    expect(calls, greaterThan(before));
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('window_retries_handshake_and_preserves_pending_edit', (
    tester,
  ) async {
    await pair(tester);
    final draft = File('${home.parent.path}/Itinerary/Trip.txt')
      ..writeAsStringSync('bus');
    await tester.tap(find.text('Check now'));
    await tester.pumpAndSettle();
    expect(find.textContaining('Upload pending'), findsOneWidget);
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
    cut = true;
    await tester.pump(const Duration(seconds: 31));
    await tester.pumpAndSettle();
    expect(find.textContaining('Retrying in 30 seconds'), findsOneWidget);
    expect(find.textContaining('Stopped'), findsNothing);
    expect(draft.readAsStringSync(), 'bus');
    expect(pending()['key'], key);
    expect(pending()['bytes'], bytes);

    cut = false;
    allowUpload = true;
    await tester.pump(const Duration(seconds: 31));
    await tester.pumpAndSettle();
    expect(body, 'bus');
    expect(version, 2);
    expect(putKeys, [key]);
    expect(find.textContaining('Stopped'), findsNothing);
    final journal = jsonDecode(
      File('${home.path}/pair.json').readAsStringSync(),
    ) as Map<String, dynamic>;
    expect(
      ((journal['entries'] as Map<String, dynamic>)['Trip.txt']
          as Map<String, dynamic>)['pending'],
      isNull,
    );
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('denied_comparison_stops_checks', (tester) async {
    final draft = await conflict(tester);
    denied = true;
    await tester.tap(find.text('Save Files copy of Trip.txt'));
    await tester.pumpAndSettle();
    expect(find.textContaining('Stopped'), findsOneWidget);
    expect(find.textContaining('Trip.txt'), findsNothing);
    final stopped = calls;
    await tester.pump(const Duration(minutes: 1));
    expect(calls, stopped);
    expect(draft.readAsStringSync(), 'bus');
  });

  Future<void> tap(WidgetTester tester, String label) async {
    final button = find.text(label);
    await tester.ensureVisible(button);
    await tester.tap(button);
    await tester.pumpAndSettle();
  }

  testWidgets('nested_sync_requires_local_confirmation', (tester) async {
    await pair(tester);
    await tap(tester, 'Include new files and subfolders');
    expect(find.textContaining('already in this folder'), findsOneWidget);
    final before = calls;
    await tester.pump(const Duration(seconds: 31));
    expect(calls, before);
    await tap(tester, 'Cancel');
    await tap(tester, 'Include new files and subfolders');
    await tap(tester, 'Send and receive new files');
    expect(find.textContaining('Two-way creation is on'), findsOneWidget);
    await tester.pumpWidget(const SizedBox());
    await connect(tester);
    expect(find.textContaining('Two-way creation is on'), findsOneWidget);
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('denied_expansion_does_not_send_local_files', (tester) async {
    await pair(tester);
    final file = File('${home.parent.path}/Itinerary/Local.txt')
      ..writeAsStringSync('private');
    await tap(tester, 'Include new files and subfolders');
    denied = true;
    final before = calls;
    await tap(tester, 'Send and receive new files');
    expect(find.textContaining('Stopped'), findsOneWidget);
    expect(calls, before + 1);
    expect(file.readAsStringSync(), 'private');
  });

  testWidgets('pair_in_window_and_stop_on_denial', (tester) async {
    await pair(tester);
    denied = true;
    await tester.pump(const Duration(seconds: 31));
    await tester.pumpAndSettle();
    expect(find.textContaining('Stopped'), findsOneWidget);
    expect(find.textContaining('Trip.txt'), findsNothing);
    final stopped = calls;
    await tester.pump(const Duration(minutes: 1));
    expect(calls, stopped);
    await tester.tap(find.text('Disconnect'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Keep copies and disconnect'));
    await tester.pumpAndSettle();
    expect(File('${home.path}/pair.json').existsSync(), isFalse);
    expect(
      home.parent
          .listSync(recursive: true)
          .whereType<File>()
          .single
          .readAsStringSync(),
      'train',
    );
  });

  testWidgets('different_home_cannot_resume', (tester) async {
    await pair(tester);
    await tester.pumpWidget(const SizedBox());
    current = 'other';
    final before = calls;
    await connect(tester);
    expect(calls, before);
    expect(find.textContaining('Trip.txt'), findsNothing);
  });

  testWidgets('cancelled_login_returns_to_setup', (tester) async {
    cancelled = true;
    await connect(tester);
    expect(find.text('Sign in'), findsOneWidget);
    expect(calls, 0);
    expect(home.listSync(), isEmpty);
  });
}
