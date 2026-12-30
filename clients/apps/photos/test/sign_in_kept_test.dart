import 'dart:async';
import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:jose_plus/jose.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/account_selection.dart' show writeSelectionFile;

import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart' show shownAddress;

import 'support/app_fixture.dart';
import 'support/consent_fixture.dart';

void main() {
  late JsonWebKey key;
  late Consent c;

  setUpAll(() => key = JsonWebKey.generate('RS256', keyBitLength: 2048));
  setUp(() async {
    c = Consent(key);
    await c.setUp();
  });
  tearDown(() => c.tearDown());

  bool signedInAs(String who) =>
      find.bySemanticsLabel('Account, $who').evaluate().isNotEmpty;

  group('while the sign-in is being kept', () {
    Finder around(Finder inner) =>
        find.ancestor(of: inner, matching: find.byType(TextButton));

    testWidgets(
      'every_other_action_waits_and_the_account_opens_when_it_is_kept',
      (tester) async {
        await c.followHomeWithDan(tester);
        final selectionWriteFinished = Completer<void>();
        await c.pumpApp(
          tester,
          write: (file, contents) async {
            await writeSelectionFile(file, contents);
            final written = jsonDecode(contents) as Map<String, Object?>;
            if (written['account'] != c.alexKey.toString()) return;
            if (!selectionWriteFinished.isCompleted) {
              selectionWriteFinished.complete();
            }
          },
        );
        final gate = await c.keeping(tester);
        final selection = c.selectionFile.readAsStringSync();

        expect(c.signInEnabled(tester), isFalse);
        for (final button in [
          c.textButton("Don't follow ${shownAddress(Uri.parse(home))}"),
          c.textButton('Use a different address'),
          around(c.openDan()),
        ]) {
          expect(tester.widget<TextButton>(button).onPressed, isNull);
          await tester.tap(button, warnIfMissed: false);
        }
        await tester.tap(c.signIn(), warnIfMissed: false);
        await tester.pump();
        expect(
          c.text('Sign in to ${shownAddress(Uri.parse(home))}'),
          findsOneWidget,
        );
        expect(c.selectionFile.readAsStringSync(), selection);
        expect(c.browser.opened, hasLength(1));

        gate.complete();
        await settle(tester, done: () => signedInAs('Alex'));
        await tester.pump();
        for (var i = 0; i < 80 && !selectionWriteFinished.isCompleted; i++) {
          await real(
            tester,
            () => Future<void>.delayed(const Duration(milliseconds: 25)),
          );
          await tester.pump();
        }
        expect(selectionWriteFinished.isCompleted, isTrue);
        expect(c.sessions.adopted, ['$home $subject']);
        expect(c.selection, {
          'account': c.alexKey.toString(),
          'pendingServer': null,
        });
      },
    );

    testWidgets(
      'closing_the_app_while_it_is_kept_keeps_the_account_and_selects_nothing',
      (tester) async {
        await c.followHomeWithDan(tester);
        await c.pumpApp(tester);
        final selection = c.selectionFile.readAsStringSync();
        final gate = await c.keeping(tester);

        await c.close(tester);
        gate.complete();
        await settle(tester, done: () => c.sessions.returned == 1);
        await elapse(tester);
        await elapse(tester);

        expect(c.sessions.adopted, ['$home $subject']);
        expect(c.kept()['accounts.json'], contains(subject));
        expect(c.phone.secrets.values.values, contains(refreshToken));
        expect(c.phone.secrets.values.values, contains('refresh-dan'));
        expect(c.selectionFile.readAsStringSync(), selection);
        expect(tester.takeException(), isNull);
        expect(c.logged, isEmpty);
        c.expectPrivate(tester);
      },
    );

    testWidgets(
      'closing_the_app_while_it_is_kept_then_refused_writes_nothing_and_throws_nothing',
      (tester) async {
        await c.followHomeWithDan(tester);
        await c.pumpApp(tester);
        final selection = c.selectionFile.readAsStringSync();
        final before = c.kept();
        c.sessions.refuse = AdoptFailure.accountLocked;
        final gate = await c.keeping(tester);

        await c.close(tester);
        gate.complete();
        await settle(tester, done: () => c.sessions.returned == 1);
        await elapse(tester);
        await elapse(tester);

        expect(c.sessions.adopted, ['$home $subject']);
        expect(c.sessions.returned, 1);
        expect(tester.takeException(), isNull);
        expect(c.selectionFile.readAsStringSync(), selection);
        expect(c.kept(), before);
        expect(c.logged, isEmpty);
      },
    );

    testWidgets('the_address_screen_cannot_be_left_while_it_is_kept', (
      tester,
    ) async {
      await c.followHomeWithDan(tester);
      await c.pumpApp(tester);
      await c.connectHome(tester);
      final gate = await c.keeping(tester);

      expect(
        tester
            .widget<IconButton>(
              find.ancestor(
                of: find.byType(BackButtonIcon),
                matching: find.byType(IconButton),
              ),
            )
            .onPressed,
        isNull,
      );
      await tester.binding.handlePopRoute();
      await tester.pump();
      expect(c.text(shownAddress(Uri.parse(home))), findsOneWidget);

      gate.complete();
      await settle(tester, done: () => signedInAs('Alex'));
      expect(c.sessions.adopted, ['$home $subject']);
    });
  });

  group('what a kept sign-in leaves behind', () {
    /// The records of one account in the accounts file, as stored.
    List<Object?> recordOf(String account) {
      final file = jsonDecode(
        c.phone.accountsFile.readAsStringSync(),
      ) as Map<String, Object?>;
      return [
        for (final record in file['accounts']! as List<Object?>)
          if ((record! as Map<String, Object?>)['account_id'] == account)
            record,
      ];
    }

    Future<void> signInAndOpen(WidgetTester tester) async {
      await tester.tap(c.signIn());
      await settle(tester, done: () => signedInAs('Alex'));
      await elapse(tester);
    }

    testWidgets('another_account_is_never_signed_out_or_touched', (
      tester,
    ) async {
      await c.followHomeWithDan(tester);
      final selectionWriteStarted = Completer<void>();
      final selectionWritten = Completer<void>();
      final releaseSelectionWrite = Completer<void>();
      await c.pumpApp(
        tester,
        write: (file, contents) async {
          final written = jsonDecode(contents) as Map<String, Object?>;
          final isAlexSelection =
              written['account'] == c.alexKey.toString() &&
              written['pendingServer'] == null;
          if (isAlexSelection) {
            if (!selectionWriteStarted.isCompleted) {
              selectionWriteStarted.complete();
            }
            await releaseSelectionWrite.future;
          }
          await writeSelectionFile(file, contents);
          if (isAlexSelection && !selectionWritten.isCompleted) {
            selectionWritten.complete();
          }
        },
      );
      final dan = recordOf(danSubject);
      final secret = c.phone.secrets.values[refreshTokenKey(c.danKey)];
      final originalSelection = c.selectionFile.readAsStringSync();
      expect(c.selection, {'account': null, 'pendingServer': home});

      await tester.tap(c.signIn());
      await settle(tester, done: () => selectionWriteStarted.isCompleted);
      expect(signedInAs('Alex'), isFalse, reason: 'not saved yet');
      expect(selectionWriteStarted.isCompleted, isTrue);
      expect(selectionWritten.isCompleted, isFalse);
      expect(c.selectionFile.readAsStringSync(), originalSelection);

      releaseSelectionWrite.complete();
      await settle(tester, done: () => selectionWritten.isCompleted);
      expect(
        selectionWritten.isCompleted,
        isTrue,
        reason: 'atomic write completed',
      );

      expect(recordOf(danSubject), dan);
      expect(c.phone.secrets.values[refreshTokenKey(c.danKey)], secret);
      expect(c.server.paths.where((p) => p.contains('revoke')), isEmpty);
      expect(c.selection, {
        'account': c.alexKey.toString(),
        'pendingServer': null,
      });
    });

    testWidgets('signing_in_again_updates_the_account_in_place', (
      tester,
    ) async {
      await c.followHomeWithDan(tester);
      await real(
        tester,
        () => c.phone.sessions().adopt(
          serverAt(home),
          signedIn(refresh: 'refresh-old'),
        ),
      );
      final dan = recordOf(danSubject);
      await c.pumpApp(tester);

      await signInAndOpen(tester);

      expect(recordOf(subject), hasLength(1), reason: 'no duplicate');
      expect(c.phone.secrets.values[refreshTokenKey(c.alexKey)], refreshToken);
      expect(recordOf(danSubject), dan);
      expect(c.phone.secrets.values[refreshTokenKey(c.danKey)], 'refresh-dan');
    });

    testWidgets(
      'a_signed_out_page_that_was_closed_shows_the_new_account_to_open',
      (tester) async {
        await c.followHomeWithDan(tester);
        await real(
          tester,
          () => c.phone.sessions().adopt(
            serverAt(home),
            signedIn(account: carlSubject, name: 'Carl', sid: 'sid-carl'),
          ),
        );
        c.phone.secrets.values.remove(refreshTokenKey(c.carlKey));
        c.select(account: c.carlKey.toString());
        await c.pumpApp(tester);
        expect(
          c.text('Sign in to ${shownAddress(Uri.parse(home))}'),
          findsOneWidget,
        );
        final selection = c.selectionFile.readAsStringSync();
        final gate = await c.keeping(tester);

        await c.close(tester);
        gate.complete();
        await settle(tester, done: () => c.sessions.returned == 1);
        await elapse(tester);
        await c.pumpApp(tester);

        expect(c.selectionFile.readAsStringSync(), selection);
        expect(
          c.text('Sign in to ${shownAddress(Uri.parse(home))}'),
          findsOneWidget,
        );
        expect(c.textContaining('Open Dan'), findsOneWidget);
        expect(c.textContaining('Open Alex'), findsOneWidget);
        expect(find.byTooltip('Account'), findsNothing);
      },
    );

    testWidgets('with_nothing_selected_the_only_live_account_opens', (
      tester,
    ) async {
      await real(
        tester,
        () => c.phone.seed(
          account: signedIn(
            account: carlSubject,
            name: 'Carl',
            sid: 'sid-carl',
          ),
        ),
      );
      c.phone.secrets.values.remove(refreshTokenKey(c.carlKey));
      await c.pumpApp(tester);
      expect(
        c.text('Sign in to ${shownAddress(Uri.parse(home))}'),
        findsOneWidget,
      );
      final gate = await c.keeping(tester);

      await c.close(tester);
      gate.complete();
      await settle(tester, done: () => c.sessions.returned == 1);
      await elapse(tester);
      await c.pumpApp(tester);
      await settle(tester, done: () => signedInAs('Alex'));

      expect(c.selectionFile.existsSync(), isFalse);
      expect(find.bySemanticsLabel('Account, Alex'), findsOneWidget);
    });
  });
}
