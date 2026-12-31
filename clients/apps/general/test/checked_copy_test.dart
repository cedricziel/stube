import 'dart:async';
import 'dart:convert';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:general/checked_copy.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/desktop_folder.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/german_screen.dart';

const root = 'stube:files:folder:00000000-0000-4000-8000-000000000001';
const folder = 'stube:files:folder:00000000-0000-4000-8000-000000000002';
const nested = 'stube:files:folder:00000000-0000-4000-8000-000000000003';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  late DesktopFolder source;
  late http.Client server;
  late List<String> calls;
  Object? button;
  late bool corrupt, denied, active, changed, stop;
  setUp(() {
    stop = corrupt = denied = changed = false;
    active = true;
    calls = [];
    var listings = 0;
    source = DesktopFolder(
      baseUrl: Uri.https('example.org'),
      isCurrent: () => active,
      httpClient: server = MockClient((req) async {
        expect(req.method, 'GET');
        final path = req.url.path;
        if (path.endsWith('/content')) {
          return denied
              ? http.Response(
                  '{"type":"urn:stube:problem:not-found"}',
                  404,
                  headers: {'content-type': 'application/problem+json'},
                )
              : http.Response('abc', 200);
        }
        final home = path.contains(root.split(':').last);
        final inner = path.contains(nested.split(':').last);
        if (inner) listings++;
        final items = path.endsWith('/spaces')
            ? [
                {'kind': 'home', 'root': root},
              ]
            : [
                if (!inner || !changed || listings == 1)
                  {
                    'id': home
                        ? folder
                        : inner
                        ? nested.replaceFirst('folder', 'file')
                        : nested,
                    'parent': home
                        ? root
                        : inner
                        ? nested
                        : folder,
                    'name': home
                        ? 'Trip'
                        : inner
                        ? '.notes'
                        : 'Day',
                    'kind': inner ? 'file' : 'folder',
                    'origin': 'managed',
                    if (inner) 'blake3': digest(utf8.encode('abc')),
                  },
              ];
        return http.Response(
          jsonEncode({'items': items, 'next_cursor': null}),
          200,
          headers: {'content-type': 'application/json'},
        );
      }),
    );
    final saved = <int>[];
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(
          const MethodChannel('dev.stube.general/checked'),
          (call) async {
            calls.add(call.method);
            switch (call.method) {
              case 'choose':
                button = call.arguments;
                if (stop) active = false;
                return 'Stube-New';
              case 'enter':
                expect(call.arguments, 'Day');
              case 'create':
                expect(call.arguments, '.notes');
              case 'append':
                saved.addAll(call.arguments as Uint8List);
              case 'reopen':
                if (corrupt) saved[0]++;
              case 'read':
                return saved.isEmpty
                    ? null
                    : Uint8List.fromList([saved.removeAt(0)]);
            }
            return null;
          },
        );
  });
  Future<String> run() async => checkedCopy(
    source,
    (await source.folders()).single,
    () => active,
    CheckedCopyLifetime(),
  );
  for (final stall in ['listing', 'download before headers', 'download body']) {
    testWidgets('stops a stalled $stall', (tester) async {
      final download = stall != 'listing';
      final streaming = stall == 'download body';
      final lifetime = CheckedCopyLifetime();
      final reply = Completer<void>();
      final body = streaming ? StreamController<List<int>>() : null;
      var aborted = false;
      final stalled = DesktopFolder(
        baseUrl: Uri.https('example.org'),
        isCurrent: () => !lifetime.stopped,
        httpClient: MockClient.streaming((request, _) async {
          final path = request.url.path;
          if (download
              ? path.endsWith('/content')
              : path.contains(nested.split(':').last)) {
            if (request case http.Abortable(:final abortTrigger?)) {
              unawaited(
                abortTrigger.then((_) {
                  aborted = true;
                }),
              );
            }
            if (body != null) return http.StreamedResponse(body.stream, 200);
            await reply.future;
          }
          return server.send(http.Request('GET', request.url));
        }),
      );
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          home: CheckedCopyPage(
            source: stalled,
            active: () => !lifetime.stopped,
            lifetime: lifetime,
          ),
        ),
      );
      await tester.pump();
      await tester.tap(find.text('Trip'));
      await tester.pump();
      expect(calls.last, download ? 'create' : 'enter');
      if (download) {
        if (body != null) expect(body.hasListener, isTrue);
        lifetime.stop();
      } else {
        await tester.pumpWidget(const SizedBox.shrink());
      }
      await tester.pump();
      expect(aborted, isTrue);
      expect(calls, [
        'choose',
        'enter',
        if (download) ...['create', 'close'],
        'leave',
        'finish',
      ]);
      await tester.pumpWidget(const SizedBox.shrink());
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          home: CheckedCopyPage(
            source: source,
            active: () => active,
            lifetime: CheckedCopyLifetime(),
          ),
        ),
      );
      await tester.pump();
      await tester.tap(find.text('Trip'));
      await tester.pumpAndSettle();
      expect(find.textContaining('1 verified'), findsOneWidget);
      final completed = calls.toList();
      reply.complete();
      if (body != null) {
        expect(body.hasListener, isFalse);
        body.add([1]);
        unawaited(body.close());
      }
      await tester.pump();
      expect(calls, completed);
    });
  }
  test('checks reopened nested files', () async {
    expect(await run(), contains('1 verified'));
    expect(button, 'Save new copy here');
    expect(calls, [
      'choose',
      'enter',
      'create',
      'append',
      'reopen',
      'read',
      'read',
      'read',
      'read',
      'close',
      'leave',
      'finish',
    ]);
  });
  test('reports incomplete copies', () async {
    corrupt = true;
    expect(await run(), contains('0 verified'));
    denied = true;
    calls.clear();
    expect(await run(), contains('Day/.notes'));
    expect(calls, isNot(contains('append')));
  });
  test('a stale picker cannot start a download', () async {
    stop = true;
    await expectLater(run(), throwsStateError);
    expect(calls, ['choose', 'finish']);
  });
  test('reports a changed listing', () async {
    changed = true;
    expect(await run(), contains('Incomplete'));
  });
  testWidgets('chooses a destination explicitly', (tester) async {
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: CheckedCopyPage(
          source: source,
          active: () => active,
          lifetime: CheckedCopyLifetime(),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.textContaining('hidden'), findsOneWidget);
    expect(calls, isEmpty);
    await tester.tap(find.text('Trip'));
    await tester.pumpAndSettle();
    expect(find.textContaining('1 verified'), findsOneWidget);
  });
  for (final (language, scale) in [
    (StubeLanguage.german, 1.0),
    (StubeLanguage.germanFormal, 2.0),
  ]) {
    testWidgets('the_checked_copy_is_in_${language.name}', (tester) async {
      changed = true;
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          builder: (context, child) => MediaQuery(
            data: MediaQuery.of(context)
                .copyWith(textScaler: TextScaler.linear(scale)),
            child: StubeLanguageScope(
              language: language,
              chosen: language,
              child: child!,
            ),
          ),
          home: StubeTranslated(
            child: CheckedCopyPage(
              source: source,
              active: () => active,
              lifetime: CheckedCopyLifetime(),
            ),
          ),
        ),
      );
      final formal = language == StubeLanguage.germanFormal;
      await tester.pump();
      expect(find.text('Geprüfte Kopie eines Ordners'), findsOneWidget);
      expectGerman(tester, formal: formal);
      await tester.scrollUntilVisible(find.text('Trip'), 100);
      await tester.tap(find.text('Trip'));
      await tester.pumpAndSettle();
      expect(
        find.textContaining('Stube-New · 1 Datei geprüft'),
        findsOneWidget,
      );
      expect(button, 'Neue Kopie hier speichern');
      expect(find.textContaining('Unvollständig'), findsOneWidget);
      expect(find.textContaining('Trip/Day/: Inhalt hat sich'), findsOneWidget);
    });
  }
}
