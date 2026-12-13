import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/signed_in_screen.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/app_fixture.dart';

void main() {
  late Directory locks;

  setUp(() async {
    locks = await Directory.systemTemp.createTemp('photos-signed-in');
  });

  tearDown(() async {
    await locks.delete(recursive: true);
  });

  AccountSession session({String? name, String? household}) {
    final server = serverAt(home, name: 'Family server');
    final record = AccountRecord(
      server: Uri.parse(home),
      accountId: 'stube:identity:account:opaque-account',
      name: name,
      household: household,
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

  Future<void> pump(
    WidgetTester tester,
    AccountSession session, {
    String? notice,
  }) => tester.pumpWidget(
    MaterialApp(
      theme: StubeTheme.light(),
      home: SignedInScreen(session: session, notice: notice),
    ),
  );

  testWidgets('shows_account_server_and_backup_context', (tester) async {
    await pump(tester, session(name: 'Alex'));

    expect(find.text('Photos'), findsOneWidget);
    expect(find.text('Signed in as Alex'), findsOneWidget);
    expect(find.textContaining('Family server'), findsOneWidget);
    expect(find.textContaining(home), findsOneWidget);
    expect(find.text('Photo backup'), findsOneWidget);
    expect(find.text('Not available yet'), findsOneWidget);
    expect(find.text('opaque-account'), findsNothing);
  });

  testWidgets('omits_opaque_identifiers_when_name_is_missing', (tester) async {
    await pump(
      tester,
      session(household: 'stube:identity:household:opaque-household'),
    );

    expect(find.text('Signed in'), findsOneWidget);
    expect(find.textContaining('Family server'), findsOneWidget);
    expect(find.textContaining(home), findsOneWidget);
    expect(find.text('opaque-account'), findsNothing);
    expect(find.text('opaque-household'), findsNothing);
    expect(find.textContaining('household:'), findsNothing);
  });

  testWidgets('announces_the_selection_notice', (tester) async {
    final semantics = tester.ensureSemantics();
    await pump(
      tester,
      session(name: 'Alex'),
      notice: "This phone couldn't save which account to open next time.",
    );

    final notice = find.text(
      "This phone couldn't save which account to open next time.",
    );
    expect(notice, findsOneWidget);
    expect(tester.getSemantics(notice).flagsCollection.isLiveRegion, isTrue);
    semantics.dispose();
  });
}
