import 'dart:convert';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:general/checked_copy.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/desktop_folder.dart';
import 'package:stube_ui/stube_ui.dart';

const root = 'stube:files:folder:00000000-0000-4000-8000-000000000001';
const folder = 'stube:files:folder:00000000-0000-4000-8000-000000000002';
const nested = 'stube:files:folder:00000000-0000-4000-8000-000000000003';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  late DesktopFolder source;
  late List<String> calls;
  late bool corrupt, denied, active, changed, stop;
  setUp(() {
    stop = corrupt = denied = changed = false;
    active = true;
    calls = [];
    var listings = 0;
    source = DesktopFolder(
      baseUrl: Uri.https('example.org'),
      isCurrent: () => active,
      httpClient: MockClient((req) async {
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
  Future<String> run() async =>
      checkedCopy(source, (await source.folders()).single, () => active);
  test('checks reopened nested files', () async {
    expect(await run(), contains('1 verified'));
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
        home: CheckedCopyPage(source: source, active: () => active),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.textContaining('hidden'), findsOneWidget);
    expect(calls, isEmpty);
    await tester.tap(find.text('Trip'));
    await tester.pumpAndSettle();
    expect(find.textContaining('1 verified'), findsOneWidget);
  });
}
