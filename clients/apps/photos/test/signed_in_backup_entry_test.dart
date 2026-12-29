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
    () async => locks = await Directory.systemTemp.createTemp('backup-entry'),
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
    void Function(AccountSession)? onBackup,
    bool library = true,
    bool Function(AccountSession)? isActive,
  }) => MaterialApp(
    theme: StubeTheme.light(),
    home: SignedInScreen(
      session: active,
      httpClient: MockClient((_) async => http.Response('{}', 404)),
      isSessionActive: isActive ?? (_) => true,
      onAuthenticationFailure: (_) async {},
      onBackup: onBackup,
      libraryContentBuilder: library
          ? (_) => const Center(child: Text('Library slot'))
          : null,
    ),
  );

  Future<void> openPicker(WidgetTester tester) async {
    await tester.tap(find.byTooltip('Account'));
    await tester.pumpAndSettle();
  }

  final picker = find.byKey(const ValueKey<String>('photos-settings'));
  Finder backup() => find.descendant(
    of: picker,
    matching: find.widgetWithText(ListTile, 'Photo backup'),
  );

  group('from the account menu', () {
    testWidgets('Backup is offered and opens the screen for this account', (
      tester,
    ) async {
      final active = session();
      final opened = <AccountSession>[];
      await tester.pumpWidget(screen(active, onBackup: opened.add));
      await openPicker(tester);

      await tester.tap(backup());
      await tester.pumpAndSettle();

      expect(opened, hasLength(1));
      expect(identical(opened.single, active), isTrue);
      // Settings stays, so Back from Backup returns to it.
      expect(picker, findsOneWidget);
    });

    testWidgets('is absent when the app offers no backup screen', (
      tester,
    ) async {
      await tester.pumpWidget(screen(session()));
      await openPicker(tester);

      expect(picker, findsOneWidget);
      expect(backup(), findsNothing);
    });

    testWidgets(
      'does nothing for a session that ended while the menu was open',
      (tester) async {
        final active = session();
        var live = true;
        final opened = <AccountSession>[];
        await tester.pumpWidget(
          screen(active, onBackup: opened.add, isActive: (_) => live),
        );
        await openPicker(tester);
        final tap = tester.widget<ListTile>(backup()).onTap!;

        live = false;
        tap();
        await tester.pumpAndSettle();

        expect(opened, isEmpty);
      },
    );
  });

  group('without a library', () {
    testWidgets('the Backup tile opens the screen', (tester) async {
      final opened = <AccountSession>[];
      await tester.pumpWidget(
        screen(session(), onBackup: opened.add, library: false),
      );

      await tester.tap(find.text('Photo backup'));
      // The albums below stay loading: the token lock is real file I/O.
      await tester.pump();
      await tester.pump(const Duration(seconds: 1));

      expect(opened, hasLength(1));
      expect(find.text('Not available yet'), findsNothing);
    });

    testWidgets('stays "Not available yet" when no screen is offered', (
      tester,
    ) async {
      await tester.pumpWidget(screen(session(), library: false));

      expect(find.text('Not available yet'), findsOneWidget);
    });
  });
}
