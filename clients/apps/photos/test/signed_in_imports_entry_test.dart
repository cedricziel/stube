import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/signed_in_screen.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/app_fixture.dart';

void main() {
  late Directory locks;

  setUp(
    () async => locks = await Directory.systemTemp.createTemp('imports-entry'),
  );
  tearDown(() => locks.delete(recursive: true));

  AccountSession session() {
    final server = serverAt(home, name: 'Family server');
    final record = AccountRecord(
      server: Uri.parse(home),
      accountId: 'stube:identity:account:ada',
      name: 'Ada',
    );
    return AccountSession(
      record: record,
      server: server,
      tokens: TokenManager.forAccount(
        server: record.server,
        accountId: record.accountId,
        secrets: FakeSecrets(),
        tokenEndpoint: server.metadata!.tokenEndpoint,
        clientId: 'stube-app-photos',
        lockDirectory: locks,
      ),
    );
  }

  Widget screen(
    AccountSession active, {
    ValueNotifier<bool>? offered,
    void Function(AccountSession)? onImports,
    bool library = true,
  }) => MaterialApp(
    theme: StubeTheme.light(),
    home: SignedInScreen(
      session: active,
      httpClient: MockClient((_) async => http.Response('{}', 404)),
      isSessionActive: (_) => true,
      onAuthenticationFailure: (_) async {},
      importsOffered: offered == null ? null : (_) => offered,
      onImports: onImports,
      libraryContentBuilder: library
          ? (_) => const Center(child: Text('Library slot'))
          : null,
    ),
  );

  final entryInPicker = find.widgetWithText(TextButton, 'Imports');
  final entryInDetails = find.text('Shared photos');

  Future<void> openPicker(WidgetTester tester) async {
    await tester.tap(find.byTooltip('Account'));
    await tester.pumpAndSettle();
  }

  group('from the account menu', () {
    testWidgets('Imports appears only while the account has imports to show, '
        'and opens them for this account', (tester) async {
      final active = session();
      final offered = ValueNotifier<bool>(false);
      final opened = <AccountSession>[];
      await tester.pumpWidget(
        screen(active, offered: offered, onImports: opened.add),
      );
      await openPicker(tester);
      expect(entryInPicker, findsNothing);

      offered.value = true;
      await tester.pump();
      expect(entryInPicker, findsOneWidget);

      await tester.tap(entryInPicker);
      await tester.pumpAndSettle();
      expect(opened, hasLength(1));
      expect(identical(opened.single, active), isTrue);

      await openPicker(tester);
      offered.value = false;
      await tester.pump();
      expect(entryInPicker, findsNothing);
    });

    testWidgets('is absent when the app offers no imports', (tester) async {
      await tester.pumpWidget(screen(session()));
      await openPicker(tester);

      expect(entryInPicker, findsNothing);
    });

    testWidgets('is absent when nothing can open it', (tester) async {
      await tester.pumpWidget(screen(session(), offered: ValueNotifier(true)));
      await openPicker(tester);

      expect(entryInPicker, findsNothing);
    });
  });

  group('on the account page, with no Library', () {
    testWidgets('Imports is a tile only while the account has imports', (
      tester,
    ) async {
      final active = session();
      final offered = ValueNotifier<bool>(false);
      final opened = <AccountSession>[];
      await tester.pumpWidget(
        screen(active, offered: offered, onImports: opened.add, library: false),
      );
      expect(entryInDetails, findsNothing);

      offered.value = true;
      await tester.pump();
      expect(entryInDetails, findsOneWidget);

      await tester.tap(entryInDetails);
      await tester.pumpAndSettle();
      expect(opened, hasLength(1));

      offered.value = false;
      await tester.pump();
      expect(entryInDetails, findsNothing);
    });
  });
}
