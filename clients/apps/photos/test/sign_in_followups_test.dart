import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:ui' show Tristate;

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:jose_plus/jose.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/account_selection.dart' show writeSelectionFile;
import 'package:photos/app_root.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart' show shownAddress;

import 'support/app_fixture.dart';
import 'support/consent_fixture.dart';

const _second = 'https://second.example.org';
const _notSaved = "Couldn't save your choice on this phone. Try again.";

final _shownSecond = _second.replaceFirst('https://', '');

final shownHome = home.replaceFirst('https://', '');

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

  Finder around(Finder inner) =>
      find.ancestor(of: inner, matching: find.byType(TextButton));

  /// The controls of the pending step, each with whether it can be used.
  Map<String, bool> controls(WidgetTester tester) => {
    'Sign in': c.signInEnabled(tester),
    "Don't follow":
        tester
            .widget<TextButton>(
              c.textButton("Don't follow ${shownAddress(Uri.parse(home))}"),
            )
            .onPressed !=
        null,
    'Use a different address':
        tester
            .widget<TextButton>(c.textButton('Use a different address'))
            .onPressed !=
        null,
    'Open Dan':
        tester.widget<TextButton>(around(c.openDan())).onPressed != null,
  };

  /// The visible Back of the address screen.
  IconButton backButton(WidgetTester tester) => tester.widget<IconButton>(
    find.ancestor(
      of: find.byType(BackButtonIcon),
      matching: find.byType(IconButton),
    ),
  );

  /// Presses the system's Back, as a phone's gesture does; the calls asking the app to close.
  Future<List<MethodCall>> pressBack(WidgetTester tester) async {
    final popped = <MethodCall>[];
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      (call) async {
        if (call.method == 'SystemNavigator.pop') {
          popped.add(call);
        }
        return null;
      },
    );
    addTearDown(
      () => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        SystemChannels.platform,
        null,
      ),
    );
    await tester.binding.handlePopRoute();
    await tester.pump();
    return popped;
  }

  /// A selection write that waits for [gate], then fails as a full or locked disk does.
  Future<void> Function(File, String) failingWrite(Completer<void> gate) =>
      (file, contents) async {
        await gate.future;
        throw const FileSystemException('SENTINEL /data/user/0/x');
      };

  /// Nothing the failing write or the sign-in said is on screen, in the log or announced.
  void expectNothingPrivate(WidgetTester tester) {
    c.expectPrivate(tester);
    final shown = tester
        .widgetList<Text>(find.byType(Text))
        .map((t) => t.data ?? '')
        .join('\n');
    for (final leak in ['SENTINEL', '/data', 'sid-', 'refresh', '@']) {
      expect(shown, isNot(contains(leak)));
      expect(c.logged.join('\n'), isNot(contains(leak)));
    }
  }

  testWidgets('page_down_from_connected_back_uses_a_single_primary_scroll', (
    tester,
  ) async {
    await c.followHomeWithDan(tester);
    await c.pumpApp(tester);
    await c.connectHome(tester);

    final semantics = tester.ensureSemantics();
    final back = find.byTooltip('Back');
    for (var i = 0; i < 8; i++) {
      if (tester
              .getSemantics(back)
              .getSemanticsData()
              .flagsCollection
              .isFocused ==
          Tristate.isTrue) {
        break;
      }
      await tester.sendKeyEvent(LogicalKeyboardKey.tab);
      await tester.pump();
    }
    expect(
      tester.getSemantics(back).getSemanticsData().flagsCollection.isFocused,
      Tristate.isTrue,
    );

    await tester.sendKeyEvent(LogicalKeyboardKey.pageDown);
    await tester.pump();
    expect(tester.takeException(), isNull);
    semantics.dispose();
  });

  group('a sign-in that could not be kept', () {
    testWidgets(
      'holds_every_control_then_frees_them_and_the_retry_goes_through',
      (tester) async {
        await c.followHomeWithDan(tester);
        final selectionWritten = Completer<void>();
        await c.pumpApp(
          tester,
          write: (file, contents) async {
            await writeSelectionFile(file, contents);
            final written = jsonDecode(contents) as Map<String, Object?>;
            if (written['account'] == c.alexKey.toString() &&
                written['pendingServer'] == null &&
                !selectionWritten.isCompleted) {
              selectionWritten.complete();
            }
          },
        );
        c.sessions.refuse = AdoptFailure.accountNotSaved;
        final selection = c.selectionFile.readAsStringSync();
        expect(controls(tester).values, everyElement(isTrue));
        final gate = await c.keeping(tester);

        expect(controls(tester).values, everyElement(isFalse), reason: 'held');
        for (final button in [
          c.signIn(),
          c.textButton("Don't follow ${shownAddress(Uri.parse(home))}"),
          c.textButton('Use a different address'),
          around(c.openDan()),
        ]) {
          await tester.tap(button, warnIfMissed: false);
        }
        await tester.pump();
        expect(
          c.text('Sign in to ${shownAddress(Uri.parse(home))}'),
          findsOneWidget,
        );
        expect(c.browser.opened, hasLength(1));
        expect(c.selectionFile.readAsStringSync(), selection);

        await c.finish(tester, gate);

        expect(controls(tester).values, everyElement(isTrue), reason: 'freed');
        expect(c.selectionFile.readAsStringSync(), selection);
        c.sessions.refuse = null;
        await tester.tap(c.signIn());
        await settle(tester, done: () => signedInAs('Alex'));
        await settle(tester, done: () => selectionWritten.isCompleted);
        expect(
          selectionWritten.isCompleted,
          isTrue,
          reason: 'atomic write completed',
        );

        expect(c.browser.opened, hasLength(2), reason: 'the retry got through');
        expect(c.sessions.adopted, ['$home $subject', '$home $subject']);
        expect(c.selection, {
          'account': c.alexKey.toString(),
          'pendingServer': null,
        });
      },
    );

    testWidgets('on_the_address_screen_both_backs_are_held_then_freed', (
      tester,
    ) async {
      await c.followHomeWithDan(tester);
      await c.pumpApp(tester);
      await c.connectHome(tester);
      c.sessions.refuse = AdoptFailure.accountNotSaved;
      final gate = await c.keeping(tester);

      expect(backButton(tester).onPressed, isNull);
      expect(await pressBack(tester), isEmpty);
      expect(c.text(shownAddress(Uri.parse(home))), findsOneWidget);

      await c.finish(tester, gate);

      expect(backButton(tester).onPressed, isNotNull);
      expect(c.signInEnabled(tester), isTrue);
      await tester.tap(find.byTooltip('Back'));
      await tester.pump();
      expect(
        c.text('Sign in to ${shownAddress(Uri.parse(home))}'),
        findsOneWidget,
      );
    });
  });

  group('the system Back on the sign-in step while the sign-in is kept', () {
    /// Carl was the selected account and is now signed out (his refresh token is gone).
    Future<void> signCarlOut(WidgetTester tester) async {
      await real(
        tester,
        () => c.phone.sessions().adopt(
          serverAt(home),
          signedIn(account: carlSubject, name: 'Carl', sid: 'sid-carl'),
        ),
      );
      c.phone.secrets.values.remove(refreshTokenKey(c.carlKey));
      c.select(account: c.carlKey.toString());
    }

    /// The step of a server the person chose to follow, and the step of a signed-out account.
    for (final (name, restoreStep) in [
      ('a_pending_servers', false),
      ('a_signed_out_accounts', true),
    ]) {
      testWidgets('is_held_on_$name', (tester) async {
        await c.followHomeWithDan(tester);
        if (restoreStep) await signCarlOut(tester);
        await c.pumpApp(tester);
        expect(
          c.text('Sign in to ${shownAddress(Uri.parse(home))}'),
          findsOneWidget,
        );
        final gate = await c.keeping(tester);

        expect(await pressBack(tester), isEmpty, reason: 'app is not closed');

        expect(
          c.text('Sign in to ${shownAddress(Uri.parse(home))}'),
          findsOneWidget,
        );
        expect(c.sessions.adopted, ['$home $subject']);
        // Both steps start from a selection file (`select`), and writes replace it atomically,
        // so polling its JSON never reads a partial file.
        expect(c.selectionFile.existsSync(), isTrue);
        gate.complete();
        await settleOrFail(
          tester,
          done: () => signedInAs('Alex'),
          what: 'Alex on screen',
        );
        expect(c.selection['account'], c.alexKey.toString());
      });
    }

    testWidgets('the_account_is_saved_as_chosen_before_it_shows', (
      tester,
    ) async {
      final writeStarted = Completer<void>();
      final allowWrite = Completer<void>();
      await c.followHomeWithDan(tester);
      await signCarlOut(tester);
      await c.pumpApp(
        tester,
        write: (file, contents) async {
          final selection = jsonDecode(contents) as Map<String, Object?>;
          if (selection['account'] == c.alexKey.toString()) {
            if (!writeStarted.isCompleted) writeStarted.complete();
            await allowWrite.future;
          }
          await writeSelectionFile(file, contents);
        },
      );
      final gate = await c.keeping(tester);

      // A failure before the end must not leave the held sign-in or write waiting.
      try {
        gate.complete();
        await settleOrFail(
          tester,
          done: () => writeStarted.isCompleted,
          what: 'the selection write to start',
        );
        expect(signedInAs('Alex'), isFalse, reason: 'not saved yet');
        // The write replaces the file atomically and is held before it starts, so the file
        // still holds what it did.
        expect(c.selection['account'], c.carlKey.toString(), reason: 'held');
      } finally {
        if (!gate.isCompleted) gate.complete();
        if (!allowWrite.isCompleted) allowWrite.complete();
      }

      await settleOrFail(
        tester,
        done: () => signedInAs('Alex'),
        what: 'Alex on screen',
      );
      expect(c.selection['account'], c.alexKey.toString());
    });

    testWidgets('works_again_once_the_sign_in_is_over', (tester) async {
      await c.followHomeWithDan(tester);
      await c.pumpApp(tester);
      c.sessions.refuse = AdoptFailure.accountNotSaved;
      final gate = await c.keeping(tester);
      await c.finish(tester, gate);

      expect(await pressBack(tester), hasLength(1), reason: 'nothing holds it');
    });
  });

  group('the system Back on the first-run address screen', () {
    /// First run: no server and no account saved, so the screen has nowhere to go back to.
    Future<void> typeAndConnect(WidgetTester tester) async {
      await passWelcome(tester);
      await tester.enterText(find.byType(TextField), 'home.example.org');
      await tester.pump();
      await tester.tap(find.widgetWithText(FilledButton, 'Connect'));
    }

    testWidgets('first_run_system_back_is_held_while_a_sign_in_is_kept', (
      tester,
    ) async {
      final writeStarted = Completer<void>();
      final allowWrite = Completer<void>();
      final writeFinished = Completer<void>();
      await c.pumpApp(
        tester,
        write: (file, contents) async {
          final selection = jsonDecode(contents) as Map<String, Object?>;
          if (selection['account'] != c.alexKey.toString()) {
            await writeSelectionFile(file, contents);
            return;
          }
          if (!writeStarted.isCompleted) writeStarted.complete();
          await allowWrite.future;
          await writeSelectionFile(file, contents);
          if (!writeFinished.isCompleted) writeFinished.complete();
        },
      );
      await typeAndConnect(tester);
      await settle(tester, done: () => c.text('Found').evaluate().isNotEmpty);
      final gate = await c.keeping(tester);
      final selectionExisted = c.selectionFile.existsSync();
      final selectionBefore = selectionExisted
          ? c.selectionFile.readAsStringSync()
          : null;

      expect(await pressBack(tester), isEmpty, reason: 'app is not closed');
      expect(c.text(shownAddress(Uri.parse(home))), findsOneWidget);
      expect(c.sessions.adopted, ['$home $subject']);

      gate.complete();
      await settle(tester, done: () => writeStarted.isCompleted);
      expect(writeStarted.isCompleted, isTrue);
      expect(signedInAs('Alex'), isFalse, reason: 'not saved yet');
      expect(await pressBack(tester), isEmpty, reason: 'held while it saves');
      expect(c.selectionFile.existsSync(), selectionExisted);
      if (selectionBefore != null) {
        expect(c.selectionFile.readAsStringSync(), selectionBefore);
      }

      allowWrite.complete();
      for (var i = 0; i < 80 && !writeFinished.isCompleted; i++) {
        await real(
          tester,
          () => Future<void>.delayed(const Duration(milliseconds: 25)),
        );
        await tester.pump();
      }
      expect(writeFinished.isCompleted, isTrue);
      expect(c.selection['account'], c.alexKey.toString());
      await settle(tester, done: () => signedInAs('Alex'));
      expect(signedInAs('Alex'), isTrue);
    });

    testWidgets('first_run_system_back_is_held_while_a_server_is_added', (
      tester,
    ) async {
      await c.pumpApp(tester);
      c.server.discoveryGate = Completer<void>();
      await typeAndConnect(tester);
      await tester.pump();

      expect(await pressBack(tester), isEmpty, reason: 'app is not closed');
      expect(c.text('Found'), findsNothing);

      c.server.discoveryGate!.complete();
      await settle(tester, done: () => c.text('Found').evaluate().isNotEmpty);
      await elapse(tester);
      expect(c.text(shownAddress(Uri.parse(home))), findsOneWidget);
      expect(await pressBack(tester), hasLength(1), reason: 'held no longer');
    });

    testWidgets('first_run_system_back_still_leaves_when_nothing_is_running', (
      tester,
    ) async {
      await c.pumpApp(tester);

      expect(await pressBack(tester), hasLength(1));
    });
  });

  group('a Don\'t follow that could not be saved', () {
    testWidgets('says only that, keeps the server and offers it again', (
      tester,
    ) async {
      final semantics = tester.ensureSemantics();
      await c.followHomeWithDan(tester);
      final gate = Completer<void>();
      await c.pumpApp(tester, write: failingWrite(gate));
      final selection = c.selectionFile.readAsStringSync();

      await tester.tap(
        c.textButton("Don't follow ${shownAddress(Uri.parse(home))}"),
      );
      await tester.pump();
      expect(controls(tester).values, everyElement(isFalse), reason: 'saving');
      gate.complete();
      await settle(tester, done: () => c.text(_notSaved).evaluate().isNotEmpty);
      await elapse(tester);

      expect(controls(tester).values, everyElement(isTrue));
      expectLiveNotice(tester, _notSaved);
      expect(c.logged, ['selection_write_failed']);
      expect(c.selectionFile.readAsStringSync(), selection);
      expectNothingPrivate(tester);
      semantics.dispose();

      await c.close(tester);
      await c.pumpApp(tester);
      expect(
        c.text('Sign in to ${shownAddress(Uri.parse(home))}'),
        findsOneWidget,
      );
      expect(
        c.textButton("Don't follow ${shownAddress(Uri.parse(home))}"),
        findsOneWidget,
      );
      expect(c.selectionFile.readAsStringSync(), selection);
    });
  });

  group('an address that could not be saved', () {
    Future<void> typeAddress(WidgetTester tester, String address) async {
      await tester.tap(c.textButton('Use a different address'));
      await tester.pump();
      await tester.enterText(find.byType(TextField), address);
      await tester.pump();
    }

    testWidgets('names only its origin, keeps the draft and the server', (
      tester,
    ) async {
      await c.followHomeWithDan(tester);
      await c.pumpApp(tester);
      final selection = c.selectionFile.readAsStringSync();
      final list = File('${c.phone.root.path}/servers.json');
      if (list.existsSync()) {
        list.deleteSync();
      }
      Directory(list.path).createSync();
      const typed = 'second.example.org/join?token=SECRET#frag';
      await typeAddress(tester, typed);

      await tester.tap(find.widgetWithText(FilledButton, 'Connect'));
      await tester.pump();
      expect(backButton(tester).onPressed, isNull, reason: 'while it saves');
      expect(await pressBack(tester), isEmpty);
      expect(
        c.text('Sign in to ${shownAddress(Uri.parse(home))}'),
        findsNothing,
      );

      final notice = "Couldn't save $_shownSecond on this phone. Try again.";
      await settle(tester, done: () => c.text(notice).evaluate().isNotEmpty);
      await elapse(tester);

      expect(c.text(notice), findsOneWidget);
      expect(backButton(tester).onPressed, isNotNull, reason: 'freed');
      expect(
        tester.state<AppRootState>(find.byType(AppRoot)).addressDraft,
        typed,
      );
      expect(c.selectionFile.readAsStringSync(), selection);
      expect(c.logged, isEmpty);
      final shown = tester
          .widgetList<Text>(find.byType(Text))
          .map((t) => t.data ?? '')
          .join('\n');
      expect(shown, isNot(contains('SECRET')));
      expect(shown, isNot(contains('token')));
    });

    testWidgets('that could not be forgotten holds Back, then offers it again', (
      tester,
    ) async {
      final semantics = tester.ensureSemantics();
      await c.followHomeWithDan(tester);
      final gate = Completer<void>();
      await c.pumpApp(tester, write: failingWrite(gate));
      final selection = c.selectionFile.readAsStringSync();
      await typeAddress(tester, _second);

      await tester.tap(find.widgetWithText(FilledButton, 'Connect'));
      await tester.pump();
      expect(backButton(tester).onPressed, isNull, reason: 'while it saves');
      expect(await pressBack(tester), isEmpty);
      expect(
        c.text('Sign in to ${shownAddress(Uri.parse(home))}'),
        findsNothing,
      );

      gate.complete();
      final notice =
          "Added $_shownSecond. This phone couldn't forget that you were moving to "
          '$shownHome.';
      await settle(tester, done: () => c.text(notice).evaluate().isNotEmpty);
      await elapse(tester);

      expectLiveNotice(tester, notice);
      expect(backButton(tester).onPressed, isNotNull, reason: 'freed');
      expect(c.selectionFile.readAsStringSync(), selection);
      expect(c.logged, ['selection_write_failed']);
      expectNothingPrivate(tester);
      semantics.dispose();

      await c.close(tester);
      await c.pumpApp(tester);
      expect(
        c.text('Sign in to ${shownAddress(Uri.parse(home))}'),
        findsOneWidget,
        reason: 'still offered',
      );
      expect(c.selectionFile.readAsStringSync(), selection);
    });
  });

  group('closing the app while the sign-in is kept, then opening it again', () {
    testWidgets('shows_the_step_again_and_dont_follow_opens_the_oldest', (
      tester,
    ) async {
      await c.followHomeWithDan(tester);
      await c.pumpApp(tester);
      final selection = c.selectionFile.readAsStringSync();
      final gate = await c.keeping(tester);

      await c.close(tester);
      gate.complete();
      await settle(tester, done: () => c.sessions.returned == 1);
      await elapse(tester);
      await c.pumpApp(tester);

      expect(
        c.text('Sign in to ${shownAddress(Uri.parse(home))}'),
        findsOneWidget,
      );
      expect(c.textContaining('Open Dan'), findsOneWidget);
      expect(c.textContaining('Open Alex'), findsOneWidget);
      expect(find.byTooltip('Account'), findsNothing);
      expect(c.selectionFile.readAsStringSync(), selection);

      await tester.tap(
        c.textButton("Don't follow ${shownAddress(Uri.parse(home))}"),
      );
      for (var i = 0; i < 6 && !signedInAs('Dan'); i++) {
        await settle(tester, done: () => signedInAs('Dan'));
      }
      await elapse(tester);
      expect(
        find.bySemanticsLabel('Account, Dan'),
        findsOneWidget,
        reason: 'oldest first',
      );
      expect(c.selection, {'account': null, 'pendingServer': null});
      expect(c.kept()['accounts.json'], contains(subject), reason: 'Alex kept');
      expect(c.phone.secrets.values.values, contains(refreshToken));
      expect(c.phone.secrets.values.values, contains('refresh-dan'));
    });
  });
}
