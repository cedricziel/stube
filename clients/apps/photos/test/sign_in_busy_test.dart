import 'dart:async';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:jose_plus/jose.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart' show shownAddress;

import 'support/app_fixture.dart';
import 'support/consent_fixture.dart';
import 'support/identity_fixture.dart';

const _second = 'https://second.example.org';
const _notSaved = "Couldn't save your choice on this phone. Try again.";

void main() {
  late JsonWebKey key;
  late Consent c;

  setUpAll(() => key = JsonWebKey.generate('RS256', keyBitLength: 2048));
  setUp(() async {
    c = Consent(key);
    await c.setUp();
  });
  tearDown(() => c.tearDown());

  /// A selection write that waits for [gate], then fails or writes like the real one.
  Future<void> Function(File, String) slowWrite(
    Completer<void> gate, {
    required bool fail,
  }) => (file, contents) async {
    await gate.future;
    if (fail) {
      throw const FileSystemException('SENTINEL /data/user/0/x');
    }
    await file.writeAsString(contents);
  };

  bool enabled(WidgetTester tester, Finder button) {
    final widget = tester.widget(button);
    return switch (widget) {
      TextButton(:final onPressed) => onPressed != null,
      FilledButton(:final onPressed) => onPressed != null,
      _ => false,
    };
  }

  /// Every control of the pending step can be used.
  void expectUsable(WidgetTester tester) {
    expect(enabled(tester, c.signIn()), isTrue);
    expect(
      enabled(
        tester,
        c.textButton("Don't follow ${shownAddress(Uri.parse(home))}"),
      ),
      isTrue,
    );
    expect(enabled(tester, c.textButton('Use a different address')), isTrue);
    expect(
      enabled(
        tester,
        find.ancestor(of: c.openDan(), matching: find.byType(TextButton)),
      ),
      isTrue,
    );
  }

  group('a sign-in for another server', () {
    for (final (name, answer) in <(String, Uri? Function(Uri))>[
      ('is_closed', FakeBrowser.close),
      ('would_succeed', FakeBrowser.approveOwn),
    ]) {
      testWidgets(
        'one_that_${name}_after_the_person_moved_on_is_not_kept_or_shown_there',
        (tester) async {
          await c.followHomeWithDan(tester);
          await c.pumpApp(tester);
          c.browser.answer = answer;
          final gate = await c.startFlow(tester);

          await tester.tap(c.textButton('Use a different address'));
          await tester.pump();
          await tester.enterText(find.byType(TextField), _second);
          await tester.pump();
          await tester.tap(find.widgetWithText(FilledButton, 'Connect'));
          await settle(
            tester,
            done: () => c.text('Found').evaluate().isNotEmpty,
          );
          final before = c.kept();
          expect(c.signInEnabled(tester), isTrue, reason: 'not busy for S1');
          await c.finish(tester, gate);

          expect(
            c.sessions.adopted,
            isEmpty,
            reason: 'not kept under S2 or S1',
          );
          expect(c.kept(), before);
          expect(c.text(shownAddress(Uri.parse(_second))), findsOneWidget);
          expect(c.text('Sign-in was cancelled.'), findsNothing);
          expect(c.signInEnabled(tester), isTrue);
          expect(c.logged, ['sign_in_abandoned']);
          c.expectPrivate(tester);
        },
      );
    }
  });

  group('the page is usable again after', () {
    testWidgets('a_sign_in_that_could_not_be_kept', (tester) async {
      await c.followHomeWithDan(tester);
      await c.pumpApp(tester);
      c.sessions.refuse = AdoptFailure.accountNotSaved;
      final gate = await c.keeping(tester);
      expect(enabled(tester, c.signIn()), isFalse);

      await c.finish(tester, gate);

      expect(
        c.text("Couldn't save your sign-in on this phone. Try again."),
        findsOneWidget,
      );
      expectUsable(tester);
    });

    for (final fail in [true, false]) {
      testWidgets('a_slow_dont_follow_that_${fail ? 'fails' : 'works'}', (
        tester,
      ) async {
        await c.followHomeWithDan(tester);
        final gate = Completer<void>();
        await c.pumpApp(tester, write: slowWrite(gate, fail: fail));
        await tester.tap(
          c.textButton("Don't follow ${shownAddress(Uri.parse(home))}"),
        );
        await tester.pump();
        expect(enabled(tester, c.signIn()), isFalse, reason: 'while it saves');
        expect(
          enabled(
            tester,
            c.textButton("Don't follow ${shownAddress(Uri.parse(home))}"),
          ),
          isFalse,
        );

        gate.complete();
        await settle(
          tester,
          done: () =>
              c.text(fail ? _notSaved : 'Account, Dan').evaluate().isNotEmpty,
        );
        await elapse(tester);

        if (fail) {
          expectUsable(tester);
        } else {
          expect(find.bySemanticsLabel('Account, Dan'), findsOneWidget);
          expect(c.selection, {'account': null, 'pendingServer': null});
        }
      });
    }

    for (final fail in [true, false]) {
      testWidgets('a_slow_address_save_that_${fail ? 'fails' : 'works'}', (
        tester,
      ) async {
        await c.followHomeWithDan(tester);
        final gate = Completer<void>();
        await c.pumpApp(tester, write: slowWrite(gate, fail: fail));
        await tester.tap(c.textButton('Use a different address'));
        await tester.pump();
        await tester.enterText(find.byType(TextField), _second);
        await tester.pump();
        await tester.tap(find.widgetWithText(FilledButton, 'Connect'));
        await tester.pump();

        gate.complete();
        await settle(tester, done: () => c.text('Found').evaluate().isNotEmpty);
        await elapse(tester);

        expect(c.signInEnabled(tester), isTrue);
        expect(
          tester
              .widget<IconButton>(
                find.ancestor(
                  of: find.byType(BackButtonIcon),
                  matching: find.byType(IconButton),
                ),
              )
              .onPressed,
          isNotNull,
          reason: 'Back is free again',
        );
        await tester.tap(find.byTooltip('Back'));
        await tester.pump();
        expect(
          c.text('Sign in to ${shownAddress(Uri.parse(home))}'),
          findsOneWidget,
        );
      });
    }
  });
}
