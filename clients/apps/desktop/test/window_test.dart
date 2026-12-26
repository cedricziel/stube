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

  setUp(() {
    final laptop = Directory.systemTemp.createTempSync();
    addTearDown(() => laptop.deleteSync(recursive: true));
    home = Directory('${laptop.path}/.stube-linux')..createSync();
    denied = false;
    current = 'household';
    cancelled = false;
    calls = 0;
    transport = MockClient((request) async {
      calls++;
      expect(request.followRedirects, isFalse);
      expect(request.headers['Authorization'], 'Bearer synthetic');
      if (denied) return http.Response('{}', 403);
      final path = request.url.path;
      if (path.endsWith('/content')) return http.Response('train', 200);
      final listingHome = path.contains(root.split(':').last);
      return http.Response(
        jsonEncode({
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
              {
                'id': folder.replaceFirst('folder', 'file'),
                'parent': folder,
                'kind': 'file',
                'name': 'Trip.txt',
                'origin': 'managed',
                'blake3': digest(utf8.encode('train')),
              },
          ],
          'next_cursor': null,
        }),
        200,
        headers: {'content-type': 'application/json'},
      );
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
