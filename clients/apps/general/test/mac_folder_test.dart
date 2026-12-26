import 'dart:async';
import 'dart:convert';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:general/mac_folder.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/desktop_folder.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/fixture.dart';

const root = 'stube:files:folder:00000000-0000-4000-8000-000000000001';
const folder = 'stube:files:folder:00000000-0000-4000-8000-000000000002';
void main() {
  late Phone phone;
  late AccountSession session;
  late bool denied;
  Completer<void>? download;
  late Map<String, String>? binding;
  late List<String> reports;
  late String local;
  setUp(() async {
    phone = await Phone.create();
    session = (await phone.seed())!;
    denied = false;
    download = null;
    binding = null;
    reports = [];
    local = '';
  });
  tearDown(() => phone.dispose());
  Future<void> open(WidgetTester tester) async {
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      const MethodChannel('dev.stube.general/offline'),
      (call) async {
        final args = call.arguments as Map;
        expect(args['scope'], matches(RegExp(r'^[0-9a-f]{64}$')));
        switch (call.method) {
          case 'current':
            return binding;
          case 'inspect':
            return Uint8List.fromList(utf8.encode(local));
          case 'verify':
            return null;
          case 'create':
            expect(binding, isNull);
            return binding = {
              'folder': args['folder'] as String,
              'identity': '1:2',
              'name': 'Stube-Test',
            };
          case 'install':
            expect(args['name'], 'Trip: notes.txt');
            if (local.isNotEmpty) return false;
            local = utf8.decode(args['bytes'] as Uint8List);
            return true;
          case 'stop':
            binding = null;
            return true;
          default:
            throw StateError(call.method);
        }
      },
    );
    final client = MockClient((request) async {
      final path = request.url.path;
      if (denied) return http.Response('{}', 403);
      if (request.method == 'POST') {
        reports.add((jsonDecode(request.body) as Map)['state'] as String);
        return http.Response('', 204);
      }
      if (path.endsWith('/content')) {
        await download?.future;
        return http.Response('Train', 200);
      }
      final items = path.endsWith('/spaces')
          ? [
              {'kind': 'home', 'root': root},
            ]
          : path.contains(root.split(':').last)
          ? [
              {
                'kind': 'folder',
                'parent': root,
                'id': folder,
                'name': 'Trip',
                'origin': 'managed',
              },
            ]
          : [
              {
                'kind': 'file',
                'id': folder.replaceFirst('folder', 'file'),
                'parent': folder,
                'name': 'Trip: notes.txt',
                'origin': 'managed',
                'size': 5,
                'content_version': 1,
                'blake3': digest(utf8.encode('Train')),
              },
            ];
      return http.Response(
        jsonEncode({'items': items, 'next_cursor': null}),
        200,
        headers: {'content-type': 'application/json'},
      );
    });
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: MacFolderPage(
          storage: phone.sessions().durableFor(session),
          session: session,
          household: session.tokens.household!,
          httpClient: client,
          isCurrent: () => true,
          onAuthenticationFailure: (_) async {},
        ),
      ),
    );
    await tester.pumpAndSettle();
  }

  Future<void> tap(WidgetTester t, String label) async {
    await t.tap(find.text(label));
    await t.pumpAndSettle();
  }

  testWidgets('mac_confirm_receive_and_stop', (t) async {
    await open(t);
    await tap(t, 'Trip');
    expect(binding, isNull);
    expect(
      find.textContaining('Copies stay on this Mac even if you lose access'),
      findsOneWidget,
    );
    await tap(t, 'Create private copy');
    expect(local, 'Train');
    expect(reports, ['checked']);
    local = 'Edit';
    await tap(t, 'Check now');
    expect(reports.last, 'conflict');
    await tap(t, 'Stop and keep files');
    expect(binding, isNull);
    expect(local, 'Edit');
    expect(reports.last, 'disconnected');
  });
  testWidgets('mac_covered_receive_restores_controls', (t) async {
    download = Completer<void>();
    await open(t);
    await tap(t, 'Trip');
    await tap(t, 'Create private copy');
    expect(binding, isNotNull);
    final nav = Navigator.of(t.element(find.byType(MacFolderPage)));
    unawaited(
      nav.push<void>(MaterialPageRoute(builder: (_) => const Scaffold())),
    );
    await t.pumpAndSettle();
    download!.complete();
    await t.pumpAndSettle();
    nav.pop();
    await t.pumpAndSettle();
    expect(local, isEmpty);
    expect(reports, isEmpty);
    await tap(t, 'Check now');
    expect(local, 'Train');
  });
  testWidgets('reopen_without_files_access_shows_pending_edit', (t) async {
    await open(t);
    await tap(t, 'Trip');
    await tap(t, 'Create private copy');
    local = 'Offline edit';
    denied = true;
    await t.pumpWidget(const SizedBox());
    await open(t);
    expect(find.textContaining('1 pending'), findsOneWidget);
    expect(find.textContaining('Last check'), findsOneWidget);
    expect(reports, ['checked']);
  });
  testWidgets('mac_denial_keeps_edits', (t) async {
    binding = {'folder': folder, 'identity': '1:2', 'name': 'Stube-Test'};
    local = 'Draft';
    denied = true;
    await open(t);
    await tap(t, 'Check now');
    expect(find.textContaining('Access denied'), findsOneWidget);
    await tap(t, 'Stop and keep files');
    expect(local, 'Draft');
    expect(binding, isNull);
    expect(reports, isEmpty);
  });
}
