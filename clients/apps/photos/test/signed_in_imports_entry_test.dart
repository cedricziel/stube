import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/import/imports_offer.dart';
import 'package:photos/signed_in_screen.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/app_fixture.dart';

/// An offer that can say whether anyone still listens to it.
final class _Offer extends ValueNotifier<bool> {
  _Offer(super.value);

  bool get listened => hasListeners;
}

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

  final entryInPicker = find.widgetWithText(ListTile, 'Shared photos');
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

      // Settings stays open behind what the row opened.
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

      await tester.ensureVisible(entryInDetails);
      await tester.pump();
      await tester.tap(entryInDetails);
      // The albums below stay loading: the token lock is real file I/O.
      await tester.pump();
      await tester.pump(const Duration(seconds: 1));
      expect(opened, hasLength(1));

      offered.value = false;
      await tester.pump();
      expect(entryInDetails, findsNothing);
    });
  });

  group('when the app replaces the holder behind the offer', () {
    // What AppRoot hands the screen: one listenable that follows the current holder.
    Widget following(
      AccountSession active,
      ImportsOffer offer, {
      required bool library,
      required void Function() onAsked,
    }) => MaterialApp(
      theme: StubeTheme.light(),
      home: SignedInScreen(
        session: active,
        httpClient: MockClient((_) async => http.Response('{}', 404)),
        isSessionActive: (_) => true,
        onAuthenticationFailure: (_) async {},
        importsOffered: (_) {
          onAsked();
          return offer;
        },
        onImports: (_) {},
        libraryContentBuilder: library
            ? (_) => const Center(child: Text('Library slot'))
            : null,
      ),
    );

    testWidgets('the account page tile follows a holder that is swapped in '
        'and out, without the page being rebuilt', (tester) async {
      final offer = ImportsOffer();
      addTearDown(offer.dispose);
      var asked = 0;
      await tester.pumpWidget(
        following(session(), offer, library: false, onAsked: () => asked++),
      );
      expect(entryInDetails, findsNothing);
      final builds = asked;

      final first = _Offer(true);
      offer.follow(first);
      await tester.pump();
      expect(entryInDetails, findsOneWidget);

      final second = _Offer(false);
      offer.follow(second);
      await tester.pump();
      expect(entryInDetails, findsNothing);
      first.value = true;
      await tester.pump();
      expect(
        entryInDetails,
        findsNothing,
        reason: 'the old holder is not heard',
      );

      second.value = true;
      await tester.pump();
      expect(entryInDetails, findsOneWidget);

      offer.follow(null);
      await tester.pump();
      expect(entryInDetails, findsNothing);
      expect(asked, builds, reason: 'the page itself was never rebuilt for it');
      expect(first.listened, isFalse);
      expect(second.listened, isFalse);
    });

    testWidgets('an account menu that is already open follows it too', (
      tester,
    ) async {
      final offer = ImportsOffer();
      addTearDown(offer.dispose);
      await tester.pumpWidget(
        following(session(), offer, library: true, onAsked: () {}),
      );
      await openPicker(tester);
      expect(entryInPicker, findsNothing);

      final first = ValueNotifier<bool>(true);
      offer.follow(first);
      await tester.pump();
      expect(entryInPicker, findsOneWidget);

      final second = ValueNotifier<bool>(false);
      offer.follow(second);
      await tester.pump();
      expect(entryInPicker, findsNothing);

      second.value = true;
      await tester.pump();
      expect(entryInPicker, findsOneWidget);
    });
  });
}
