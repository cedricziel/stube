import 'dart:async';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:jose_plus/jose.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart' show shownAddress;

import 'support/app_fixture.dart';
import 'support/consent_fixture.dart';
import 'support/identity_fixture.dart';

void main() {
  late JsonWebKey key;
  late Consent c;

  setUpAll(() => key = JsonWebKey.generate('RS256', keyBitLength: 2048));
  setUp(() async {
    c = Consent(key);
    await c.setUp();
  });
  tearDown(() => c.tearDown());

  Finder backButton() => find.byTooltip('Back');

  bool signedInAs(String who) =>
      find.bySemanticsLabel('Account, $who').evaluate().isNotEmpty;

  group('one sign-in for the whole page', () {
    testWidgets('two_taps_in_one_frame_and_a_rebuild_open_one_browser', (
      tester,
    ) async {
      await c.followHomeWithDan(tester);
      await c.pumpApp(tester);
      c.browser.gate = Completer<void>();

      await tester.tap(c.signIn());
      await tester.tap(c.signIn(), warnIfMissed: false);
      await tester.pump();
      await c.rebuild(tester);
      await tester.tap(c.signIn(), warnIfMissed: false);
      await tester.pump();

      expect(c.browser.opened, hasLength(1));
      expect(c.signInEnabled(tester), isFalse);
      c.browser.gate!.complete();
      await settle(tester, done: () => signedInAs('Alex'));
    });

    for (final (name, back) in [
      ('the_address_screen_and_back', false),
      ('connecting_again_and_back_from_the_connected_step', true),
    ]) {
      testWidgets(
        'leaving_by_${name}_lets_a_new_sign_in_start_and_only_it_counts',
        (tester) async {
          await c.followHomeWithDan(tester);
          await c.pumpApp(tester);
          final first = await c.startFlow(tester);
          if (back) {
            await c.connectHome(tester);
            expect(
              c.signInEnabled(tester),
              isTrue,
              reason: 'the first is abandoned',
            );
            await tester.tap(backButton());
          } else {
            await tester.tap(c.textButton('Use a different address'));
            await tester.pump();
            await tester.tap(backButton());
          }
          await tester.pump();
          expect(
            c.text('Sign in to ${shownAddress(Uri.parse(home))}'),
            findsOneWidget,
          );
          expect(c.signInEnabled(tester), isTrue);
          final selection = c.selectionFile.readAsStringSync();
          final kept = c.kept();

          final second = await c.startFlow(tester);
          expect(c.browser.opened, hasLength(2));
          await c.finish(tester, first);
          expect(
            c.sessions.adopted,
            isEmpty,
            reason: 'the first one was dropped',
          );
          expect(c.selectionFile.readAsStringSync(), selection);
          expect(c.kept(), kept);
          expect(
            c.text('Sign in to ${shownAddress(Uri.parse(home))}'),
            findsOneWidget,
          );

          await c.finish(tester, second);
          await settle(tester, done: () => signedInAs('Alex'));
          expect(c.sessions.adopted, ['$home $subject']);
        },
      );
    }
  });

  group('choosing something else while the browser is open', () {
    final leaves =
        <
          (
            String,
            Future<void> Function(WidgetTester, Consent),
            String,
            Map<String, Object?> Function(Consent),
          )
        >[
          (
            'Open_Dan',
            (t, c) => t.tap(c.openDan()),
            'Signed in as Dan',
            (c) => {'account': c.danKey.toString(), 'pendingServer': null},
          ),
          (
            'Use_a_different_address',
            (t, c) => t.tap(c.textButton('Use a different address')),
            'Find your Stube',
            (c) => {'account': null, 'pendingServer': home},
          ),
          (
            'Dont_follow',
            (t, c) => t.tap(
              c.textButton("Don't follow ${shownAddress(Uri.parse(home))}"),
            ),
            'Signed in as Dan',
            (c) => {'account': null, 'pendingServer': null},
          ),
        ];
    for (final (name, leave, lands, expected) in leaves) {
      testWidgets(
        '${name}_abandons_the_sign_in_and_its_late_result_does_nothing',
        (tester) async {
          await c.followHomeWithDan(tester);
          await c.pumpApp(tester);
          final before = c.kept();
          final gate = await c.startFlow(tester);

          await leave(tester, c);
          await settle(tester, done: () => c.text(lands).evaluate().isNotEmpty);
          await elapse(tester);
          await c.finish(tester, gate);

          expect(
            c.text(lands),
            findsOneWidget,
            reason: 'the page the person chose',
          );
          expect(c.sessions.adopted, isEmpty);
          expect(c.kept(), before, reason: 'no account or secret written');
          expect(
            c.selection,
            expected(c),
            reason: 'only what the person chose',
          );
          expect(c.server.paths.where((p) => p.contains('revoke')), isEmpty);
          expect(c.logged, ['sign_in_abandoned']);
          expect(tester.takeException(), isNull);
          c.expectPrivate(tester);
        },
      );
    }

    testWidgets(
      'a_choice_that_cannot_be_saved_still_abandons_the_sign_in_on_the_same_panel',
      (tester) async {
        await c.followHomeWithDan(tester);
        await c.pumpApp(
          tester,
          write: (file, contents) async =>
              throw const FileSystemException('SENTINEL /data/user/0/x'),
        );
        final before = c.kept();
        final selection = c.selectionFile.readAsStringSync();
        final gate = await c.startFlow(tester);

        await tester.tap(
          c.textButton("Don't follow ${shownAddress(Uri.parse(home))}"),
        );
        await settle(
          tester,
          done: () => c
              .text("Couldn't save your choice on this phone. Try again.")
              .evaluate()
              .isNotEmpty,
        );
        expect(
          c.signInEnabled(tester),
          isTrue,
          reason: 'the first is abandoned',
        );
        await c.finish(tester, gate);

        expect(c.sessions.adopted, isEmpty);
        expect(c.kept(), before);
        expect(c.selectionFile.readAsStringSync(), selection);
        expect(c.logged, ['selection_write_failed', 'sign_in_abandoned']);
        expect(find.textContaining('SENTINEL'), findsNothing);
        c.expectPrivate(tester);
      },
    );

    for (final (name, system) in [('Back', false), ('the_system_back', true)]) {
      testWidgets(
        '${name}_abandons_the_sign_in_and_its_late_result_does_nothing',
        (tester) async {
          await c.followHomeWithDan(tester);
          await c.pumpApp(tester);
          await c.connectHome(tester);
          final before = c.kept();
          final selection = c.selectionFile.readAsStringSync();
          final gate = await c.startFlow(tester);

          if (system) {
            await tester.binding.handlePopRoute();
          } else {
            await tester.tap(backButton());
          }
          await tester.pump();
          await c.finish(tester, gate);

          expect(
            c.text('Sign in to ${shownAddress(Uri.parse(home))}'),
            findsOneWidget,
          );
          expect(c.sessions.adopted, isEmpty);
          expect(c.kept(), before);
          expect(c.selectionFile.readAsStringSync(), selection);
          expect(c.server.paths.where((p) => p.contains('revoke')), isEmpty);
          expect(c.logged, ['sign_in_abandoned']);
          expect(c.signInEnabled(tester), isTrue);
          c.expectPrivate(tester);
        },
      );
    }

    testWidgets(
      'the_connected_steps_own_address_button_abandons_the_sign_in_too',
      (tester) async {
        await c.followHomeWithDan(tester);
        await c.pumpApp(tester);
        await c.connectHome(tester);
        final before = c.kept();
        final gate = await c.startFlow(tester);

        await tester.tap(c.textButton('Use a different address'));
        await tester.pump();
        await tester.enterText(find.byType(TextField), 'home.example.org');
        await tester.pump();
        await tester.tap(find.widgetWithText(FilledButton, 'Connect'));
        await settle(tester, done: () => c.text('Found').evaluate().isNotEmpty);
        expect(
          c.signInEnabled(tester),
          isTrue,
          reason: 'the first is abandoned',
        );
        await c.finish(tester, gate);

        expect(c.sessions.adopted, isEmpty);
        expect(c.kept(), before);
        expect(c.logged, ['sign_in_abandoned']);
      },
    );

    testWidgets('closing_the_app_drops_the_sign_in_without_a_trace', (
      tester,
    ) async {
      await c.followHomeWithDan(tester);
      await c.pumpApp(tester);
      final before = c.kept();
      final selection = c.selectionFile.readAsStringSync();
      final gate = await c.startFlow(tester);

      await c.close(tester);
      await c.finish(tester, gate);

      expect(c.sessions.adopted, isEmpty);
      expect(c.kept(), before);
      expect(c.selectionFile.readAsStringSync(), selection);
      expect(tester.takeException(), isNull);
      expect(c.logged, ['sign_in_abandoned']);
      c.expectPrivate(tester);
    });
  });

  group('a sign-in that ends without an account', () {
    for (final (name, answer) in <(String, Uri? Function(Uri))>[
      ('the_browser_is_closed', FakeBrowser.close),
      ('another_attempts_state_comes_back', FakeBrowser.wrongState),
      ('the_server_refuses', FakeBrowser.refused('access_denied')),
      ('the_server_fails', FakeBrowser.refused('server_error')),
    ]) {
      testWidgets('when_${name}_nothing_is_kept_and_the_person_can_try_again', (
        tester,
      ) async {
        await c.followHomeWithDan(tester);
        await c.pumpApp(tester);
        final before = c.kept();
        final selection = c.selectionFile.readAsStringSync();
        c.browser.answer = answer;

        final gate = await c.startFlow(tester);
        await c.finish(tester, gate);

        expect(c.sessions.adopted, isEmpty);
        expect(c.kept(), before);
        expect(c.selectionFile.readAsStringSync(), selection);
        expect(c.logged, isEmpty);
        expect(c.text('You chose to follow this server.'), findsNothing);
        expect(c.signInEnabled(tester), isTrue);
        c.expectPrivate(tester);

        c.browser.answer = FakeBrowser.approveOwn;
        await tester.tap(c.signIn());
        await settle(tester, done: () => signedInAs('Alex'));
        expect(c.sessions.adopted, ['$home $subject']);
      });
    }
  });
}
