import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/signed_in_screen.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/app_fixture.dart';

final shownHome = home.replaceFirst('https://', '');

void main() {
  late Directory locks;

  setUp(() async {
    locks = await Directory.systemTemp.createTemp('photos-signed-in');
  });

  tearDown(() async {
    await locks.delete(recursive: true);
  });

  AccountSession session({
    String? name,
    String? household,
    AccountRecord? restoredRecord,
  }) {
    final server = serverAt(home, name: 'Family server');
    final record =
        restoredRecord ??
        AccountRecord(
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
    double textScale = 1,
  }) => tester.pumpWidget(
    MaterialApp(
      theme: StubeTheme.light(),
      builder: (context, child) => MediaQuery(
        data: MediaQuery.of(context)
            .copyWith(textScaler: TextScaler.linear(textScale)),
        child: child!,
      ),
      home: SignedInScreen(session: session, notice: notice),
    ),
  );

  testWidgets('shows_account_server_and_backup_context', (tester) async {
    await pump(tester, session(name: 'Alex'));

    expect(find.text('Photos'), findsOneWidget);
    expect(find.text('Signed in as Alex'), findsOneWidget);
    expect(find.textContaining('Family server'), findsOneWidget);
    expect(find.textContaining(shownHome), findsOneWidget);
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
    expect(find.textContaining(shownHome), findsOneWidget);
    expect(find.text('opaque-account'), findsNothing);
    expect(find.text('opaque-household'), findsNothing);
    expect(find.textContaining('household:'), findsNothing);
  });

  testWidgets('shows_only_canonical_origin_from_a_restored_record', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    final record = AccountRecord.fromJson({
      'server':
          'https://uri-user:uri-password@home.example.org/private-path-sentinel'
          '?access_token=query-token-sentinel#fragment-sentinel',
      'account_id': 'stube:identity:account:sensitive-account-id',
      'household': 'stube:identity:household:sensitive-household-id',
    });
    await pump(tester, session(restoredRecord: record));

    expect(find.textContaining('home.example.org'), findsOneWidget);
    final widgetText = find
        .byType(Text)
        .evaluate()
        .map((element) => (element.widget as Text).data ?? '')
        .join('\n');
    final semanticsTree = tester
        .binding
        .renderViews
        .first
        .owner!
        .semanticsOwner!
        .rootSemanticsNode!
        .toStringDeep();
    for (final sensitive in <String>[
      'uri-user',
      'uri-password',
      'private-path-sentinel',
      'query-token-sentinel',
      'fragment-sentinel',
      'stube:identity:account:sensitive-account-id',
      'sensitive-account-id',
      'stube:identity:household:sensitive-household-id',
      'sensitive-household-id',
    ]) {
      expect(widgetText, isNot(contains(sensitive)));
      expect(semanticsTree, isNot(contains(sensitive)));
    }
    semantics.dispose();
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

  testWidgets('fits_compact_width_with_large_text', (tester) async {
    tester.view.physicalSize = const Size(640, 1280);
    tester.view.devicePixelRatio = 2;
    await pump(tester, session(name: 'Alex'), textScale: 2);
    await tester.pumpAndSettle();

    expect(tester.takeException(), isNull);
    expect(find.text('Signed in as Alex'), findsOneWidget);
    await tester.drag(find.byType(ListView), const Offset(0, -600));
    await tester.pumpAndSettle();
    expect(find.text('Not available yet'), findsOneWidget);

    tester.view.resetPhysicalSize();
    tester.view.resetDevicePixelRatio();
  });
}
