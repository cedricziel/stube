import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/account_selection.dart';
import 'package:photos/main.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart' show shownAddress;

import 'support/app_fixture.dart';

const _moved = 'https://moved.example.org';

http.Response _json(Object body) => http.Response(
  jsonEncode(body),
  200,
  headers: {'content-type': 'application/json'},
);

Map<String, Object?> _discovery(String origin, {String? publicUrl}) => {
  'name': 'Home',
  'version': '0.1.0',
  'public_url': ?publicUrl,
  'modules': const <Object?>[],
  'links': {'openid-configuration': '$origin/.well-known/openid-configuration'},
};

Map<String, Object?> _openId(String origin) => {
  'issuer': origin,
  'authorization_endpoint': '$origin/oauth/authorize',
  'token_endpoint': '$origin/oauth/token',
  'jwks_uri': '$origin/.well-known/jwks.json',
};

/// How the address the old server points to answers.
enum _Moved { answers, notStube, unavailable, throws, badSetup, foreignIssuer }

final _shownMoved = _moved.replaceFirst('https://', '');
final shownHome = home.replaceFirst('https://', '');

void main() {
  late Phone phone;
  late List<Uri> asked;
  late List<http.BaseRequest> sent;
  var moved = _Moved.answers;
  var claim = _moved;
  Completer<void>? gate;
  late List<String> logged;
  final runner = ExclusionRunner();

  setUp(() async {
    phone = await Phone.create();
    asked = [];
    sent = [];
    moved = _Moved.answers;
    claim = _moved;
    gate = null;
    logged = [];
  });
  tearDown(() => phone.dispose());

  /// The saved server says it lives at [claim]; [_moved] answers as [moved] says.
  http.Client network() => MockClient((request) async {
    asked.add(request.url);
    sent.add(request);
    await gate?.future;
    final origin = request.url.origin;
    if (origin == _moved) {
      switch (moved) {
        case _Moved.answers:
          break;
        case _Moved.notStube:
          return http.Response('SENTINEL /data/user/0/secret.json', 404);
        case _Moved.unavailable:
          return http.Response('SENTINEL', 503);
        case _Moved.throws:
          throw StateError('SENTINEL /data/user/0/secret.json');
        case _Moved.badSetup:
          if (request.url.path == '/.well-known/openid-configuration') {
            return http.Response('SENTINEL', 404);
          }
        case _Moved.foreignIssuer:
          if (request.url.path == '/.well-known/openid-configuration') {
            return _json(_openId('https://evil.example.org'));
          }
      }
    }
    return switch (request.url.path) {
      '/.well-known/stube' => _json(
        _discovery(origin, publicUrl: origin == home ? claim : null),
      ),
      '/.well-known/openid-configuration' => _json(_openId(origin)),
      _ => http.Response('', 404),
    };
  });

  int movedRequests() => asked.where((u) => u.origin == _moved).length;
  int homeRequests() => asked.where((u) => u.origin == home).length;

  /// An account at [home] whose server was saved but never confirmed, on a phone that grants.
  Future<void> pump(
    WidgetTester tester, {
    bool debugServers = true,
    Future<void> Function(File, String)? write,
  }) async {
    runner.install();
    runner.answer = true;
    await real(tester, () async {
      await phone.seed(servers: [uncheckedServer(home)], signIn: false);
      await phone.sessions().adopt(serverAt(home), signedIn());
    });
    await tester.pumpWidget(
      StubeApp(
        httpClient: network(),
        openStorage: phone.open,
        secrets: phone.secrets,
        lockTimeout: const Duration(milliseconds: 200),
        debugServers: debugServers,
        selectionLog: logged.add,
        selectionWrite: write,
      ),
    );
    await settle(tester);
  }

  Finder text(String value) => find.text(value);
  Finder retry() => find.widgetWithText(FilledButton, 'Try again');

  Future<void> askAgain(WidgetTester tester) async {
    await tester.tap(retry());
    await settle(
      tester,
      done: () => text('Use $_shownMoved').evaluate().isNotEmpty,
    );
  }

  /// Everything the old account keeps: its record, its folder and its secrets.
  Map<String, String> accountState() => {
    for (final e in phone.files().entries)
      if (!e.key.endsWith('servers.json') &&
          !e.key.endsWith('selection.json') &&
          !e.key.endsWith('selection.lock'))
        e.key: e.value,
    for (final e in phone.secrets.values.entries) 'secret:${e.key}': e.value,
  };

  group('a saved server that says it moved', () {
    testWidgets('asks_before_going_anywhere_and_shows_both_addresses', (
      tester,
    ) async {
      await pump(tester);

      await askAgain(tester);

      expect(text(shownHome), findsOneWidget);
      expect(text(_shownMoved), findsOneWidget);
      expect(text('Use $_shownMoved'), findsOneWidget);
      expect(text('Keep $shownHome'), findsOneWidget);
      expect(
        text(
          "$shownHome says it's now at $_shownMoved. Only continue if you expect this.",
        ),
        findsOneWidget,
        reason: 'a claim, not a fact',
      );
      expect(find.textContaining("server's new address"), findsNothing);
      for (final address in [_moved, home]) {
        expect(
          find.ancestor(of: text(address), matching: find.byType(InkWell)),
          findsNothing,
          reason: '$address is plain text, not a link',
        );
      }
      expect(movedRequests(), 0, reason: 'nothing goes there before "Use"');
      expect(homeRequests(), 1);
      for (final button in [
        find.widgetWithText(FilledButton, 'Use $_shownMoved'),
        find.widgetWithText(TextButton, 'Keep $shownHome'),
      ]) {
        expect(
          tester.getSize(button).height,
          greaterThanOrEqualTo(kMinInteractiveDimension),
        );
      }
    });

    testWidgets('asks_and_follows_in_german', (tester) async {
      final device = tester.platformDispatcher;
      addTearDown(device.clearLocalesTestValue);
      device.localesTestValue = const [Locale('de', 'DE')];
      await pump(tester);

      await tester.tap(
        find.widgetWithText(FilledButton, 'Noch einmal versuchen'),
      );
      await settle(
        tester,
        done: () => text('$_shownMoved verwenden').evaluate().isNotEmpty,
      );
      expect(text('$shownHome behalten'), findsOneWidget);
      expect(text('Auf diesem Gerät gespeichert:'), findsOneWidget);

      await tester.tap(text('$_shownMoved verwenden'));
      await settle(
        tester,
        done: () => text('Bei $_shownMoved anmelden').evaluate().isNotEmpty,
      );
      expect(
        text(
          'Du hast den Wechsel von $shownHome zu $_shownMoved gewählt. '
          'Melde dich bei $_shownMoved an.',
        ),
        findsOneWidget,
      );
      expect(
        text('Nicht zu ${shownAddress(Uri.parse(_moved))} wechseln'),
        findsOneWidget,
      );
    });

    testWidgets('using_it_saves_the_new_server_and_moves_nothing', (
      tester,
    ) async {
      await pump(tester);
      final before = accountState();
      await askAgain(tester);

      await tester.tap(text('Use $_shownMoved'));
      await settle(
        tester,
        done: () =>
            text('Sign in to ${shownAddress(Uri.parse(_moved))}')
                .evaluate()
                .isNotEmpty,
      );

      expect(
        text('Sign in to ${shownAddress(Uri.parse(_moved))}'),
        findsOneWidget,
      );
      expect(
        text(
          'You chose to follow $shownHome to $_shownMoved. Sign in to $_shownMoved.',
        ),
        findsOneWidget,
        reason: 'the move stays a claim the person accepted',
      );
      expect(find.textContaining('verified'), findsNothing);
      expect(movedRequests(), greaterThan(0));
      final saved = await real(
        tester,
        () => FileServerStorage(File('${phone.root.path}/servers.json')).load(),
      );
      expect(saved.map((s) => s.origin.toString()), contains(_moved));
      expect(
        saved.firstWhere((s) => s.origin == Uri.parse(_moved)).metadata,
        isNotNull,
      );
      expect(
        accountState(),
        before,
        reason: 'no record, folder or secret moved',
      );
      expect(
        phone.secrets.values.keys.where((k) => k.contains('moved')),
        isEmpty,
      );
    });

    testWidgets('the_old_account_stays_listed_after_a_switch', (tester) async {
      await pump(tester);
      await askAgain(tester);
      await tester.tap(text('Use $_shownMoved'));
      await settle(
        tester,
        done: () =>
            text('Sign in to ${shownAddress(Uri.parse(_moved))}')
                .evaluate()
                .isNotEmpty,
      );

      await tester.pumpWidget(const SizedBox());
      await tester.pumpWidget(
        StubeApp(
          httpClient: network(),
          openStorage: phone.open,
          secrets: phone.secrets,
          lockTimeout: const Duration(milliseconds: 200),
        ),
      );
      await settle(tester);

      expect(
        text('Sign in to ${shownAddress(Uri.parse(_moved))}'),
        findsOneWidget,
        reason: 'followed',
      );
      await tester.tap(
        find.text("Don't follow ${shownAddress(Uri.parse(_moved))}"),
      );
      await settle(
        tester,
        done: () =>
            text("Couldn't check $shownHome right now. Try again.")
                .evaluate()
                .isNotEmpty,
      );
      expect(
        text("Couldn't check $shownHome right now. Try again."),
        findsOneWidget,
        reason: 'the old account is still there',
      );
    });

    testWidgets('keeping_the_old_one_saves_and_contacts_nothing', (
      tester,
    ) async {
      final semantics = tester.ensureSemantics();
      await pump(tester);
      final files = phone.files();
      final secrets = accountState();
      await askAgain(tester);
      final checks = runner.checks;

      await tester.tap(text('Keep $shownHome'));
      await settle(tester);
      await tester.pump(const Duration(seconds: 10));

      expect(
        text(
          'Kept $shownHome. Try again to check it, or use a different address.',
        ),
        findsOneWidget,
      );
      expect(
        find.textContaining("Couldn't"),
        findsNothing,
        reason: 'a choice is not a failure',
      );
      expectLiveNotice(
        tester,
        'Kept $shownHome. Try again to check it, or use a different address.',
      );
      semantics.dispose();
      expect(retry(), findsOneWidget);
      expect(text('Use a different address'), findsOneWidget);
      expect(movedRequests(), 0);
      expect(homeRequests(), 1, reason: 'no check on its own');
      expect(phone.files(), files, reason: 'nothing saved');
      expect(accountState(), secrets);
      expect(runner.checks, checks, reason: 'no exclusion check either');
    });

    testWidgets('each_tap_after_keeping_checks_once', (tester) async {
      await pump(tester);
      await askAgain(tester);
      await tester.tap(text('Keep $shownHome'));
      await settle(tester);

      await askAgain(tester);
      expect(homeRequests(), 2);
      await tester.tap(text('Keep $shownHome'));
      await settle(tester);
      await tester.pump(const Duration(seconds: 10));

      expect(homeRequests(), 2);
      expect(movedRequests(), 0);
    });

    testWidgets('a_second_tap_on_use_goes_to_the_new_address_once', (
      tester,
    ) async {
      await pump(tester);
      await askAgain(tester);
      gate = Completer<void>();

      await tester.tap(text('Use $_shownMoved'));
      await tester.tap(text('Use $_shownMoved'), warnIfMissed: false);
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 100)),
      );
      await tester.pump();
      gate!.complete();
      await settle(
        tester,
        done: () =>
            text('Sign in to ${shownAddress(Uri.parse(_moved))}')
                .evaluate()
                .isNotEmpty,
      );

      expect(
        asked.where(
          (u) => u.origin == _moved && u.path == '/.well-known/stube',
        ),
        hasLength(1),
      );
      expect(tester.takeException(), isNull);
      expect(
        text('Sign in to ${shownAddress(Uri.parse(_moved))}'),
        findsOneWidget,
      );
    });

    testWidgets('a_second_tap_on_try_again_while_asking_asks_once', (
      tester,
    ) async {
      await pump(tester);
      gate = Completer<void>();

      await tester.tap(retry());
      await tester.tap(retry(), warnIfMissed: false);
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 100)),
      );
      await tester.pump();

      expect(homeRequests(), 1);
      gate!.complete();
      await settle(
        tester,
        done: () => text('Use $_shownMoved').evaluate().isNotEmpty,
      );
      expect(homeRequests(), 1);
    });

    /// Picks "Use <new>" and waits for the page that follows.
    Future<void> useIt(WidgetTester tester) async {
      await tester.tap(text('Use $_shownMoved'));
      await settle(tester);
    }

    testWidgets('a_new_address_that_does_not_answer_like_a_stube_server', (
      tester,
    ) async {
      await pump(tester);
      moved = _Moved.notStube;
      final files = phone.files();
      await askAgain(tester);

      await useIt(tester);

      expect(
        text(
          "$_shownMoved didn't answer like a Stube server, so nothing changed. If "
          "you're on a public Wi-Fi or behind a proxy, sign in to the network "
          'and try again, or use a different address.',
        ),
        findsOneWidget,
      );
      expect(find.textContaining('SENTINEL'), findsNothing);
      expect(retry(), findsOneWidget, reason: 'a proxy looks the same');
      expect(text('Use a different address'), findsOneWidget);
      expect(phone.files(), files, reason: 'nothing saved');
    });

    testWidgets('a_new_address_that_is_down_offers_try_again', (tester) async {
      await pump(tester);
      moved = _Moved.unavailable;
      await askAgain(tester);

      await useIt(tester);

      expect(
        text(
          "Couldn't reach $_shownMoved. Check your connection and try again.",
        ),
        findsOneWidget,
      );
      expect(retry(), findsOneWidget);
    });

    for (final (name, mode) in [
      ('bad_sign_in_setup', _Moved.badSetup),
      ('a_sign_in_setup_for_another_issuer', _Moved.foreignIssuer),
    ]) {
      testWidgets('a_new_address_with_${name}_has_only_a_way_out', (
        tester,
      ) async {
        await pump(tester);
        moved = mode;
        final files = phone.files();
        await askAgain(tester);

        await useIt(tester);

        expect(
          text(
            "$_shownMoved's sign-in setup can't be used, so nothing changed. Use a "
            'different address.',
          ),
          findsOneWidget,
        );
        expect(
          find.text('Try again'),
          findsNothing,
          reason: 'it will not change',
        );
        expect(
          tester
              .widget<FilledButton>(
                find.widgetWithText(FilledButton, 'Use a different address'),
              )
              .onPressed,
          isNotNull,
          reason: 'the way out is the primary action',
        );
        expect(find.textContaining('SENTINEL'), findsNothing);
        expect(phone.files(), files);
      });
    }

    final insecure =
        "$shownHome pointed to an address that isn't secure. Use a different address.";

    testWidgets('a_release_build_never_offers_a_cleartext_address', (
      tester,
    ) async {
      claim = 'http://moved.example.org';
      await pump(tester, debugServers: false);

      await tester.tap(retry());
      await settle(tester);

      expect(text(insecure), findsOneWidget);
      expect(
        find.textContaining('Use http'),
        findsNothing,
        reason: 'no prompt',
      );
      expect(find.text('Try again'), findsNothing);
      expect(
        asked.where((u) => u.host == 'moved.example.org'),
        isEmpty,
        reason: 'nothing is sent to a cleartext address',
      );
    });

    for (final claimed in [
      'http://moved.example.org',
      'http://192.168.1.20',
      'http://127.0.0.2',
      'http://localhost.moved.example.org',
    ]) {
      testWidgets('a_debug_build_does_not_even_ask_about_$claimed', (
        tester,
      ) async {
        claim = claimed;
        await pump(tester);
        await tester.tap(retry());
        await settle(tester, done: () => text(insecure).evaluate().isNotEmpty);

        expect(text(insecure), findsOneWidget);
        expect(
          find.textContaining('Use http'),
          findsNothing,
          reason: 'no prompt',
        );
        expect(find.byType(AlertDialog), findsNothing);
        expect(asked.where((u) => u.scheme == 'http'), isEmpty);
      });
    }

    for (final claimed in [
      'http://localhost:8080',
      'http://127.0.0.1:8080',
      'http://[::1]:8080',
      'http://10.0.2.2:8080',
    ]) {
      testWidgets('a_debug_build_asks_about_loopback_$claimed', (tester) async {
        claim = claimed;
        await pump(tester);
        await tester.tap(retry());
        await settle(
          tester,
          done: () => find.textContaining('Use http').evaluate().isNotEmpty,
        );

        expect(find.textContaining('Use http'), findsOneWidget);
      });
    }

    testWidgets('going_back_from_the_prompt_is_a_choice_not_a_failure', (
      tester,
    ) async {
      await pump(tester);
      final files = phone.files();
      await askAgain(tester);

      await tester.binding.handlePopRoute();
      await settle(tester);

      expect(
        text(
          'Kept $shownHome. Try again to check it, or use a different address.',
        ),
        findsOneWidget,
      );
      expect(find.textContaining("Couldn't"), findsNothing);
      expect(movedRequests(), 0);
      expect(phone.files(), files);
    });

    testWidgets('a_switch_that_throws_ends_on_a_stable_page', (tester) async {
      await pump(tester);
      moved = _Moved.throws;
      final files = phone.files();
      await askAgain(tester);

      await useIt(tester);

      expect(
        text(
          "Couldn't switch $shownHome to $_shownMoved right now. Try again.",
        ),
        findsOneWidget,
      );
      expect(find.textContaining('SENTINEL'), findsNothing);
      expect(find.textContaining('StateError'), findsNothing);
      expect(retry(), findsOneWidget);
      expect(text('Use a different address'), findsOneWidget);
      expect(phone.files(), files, reason: 'nothing saved');
      expect(tester.takeException(), isNull);
    });

    testWidgets('a_second_try_after_a_failed_switch_asks_again_first', (
      tester,
    ) async {
      await pump(tester);
      moved = _Moved.unavailable;
      await askAgain(tester);
      await useIt(tester);
      final afterFirst = movedRequests();
      expect(afterFirst, greaterThan(0));
      moved = _Moved.answers;

      await askAgain(tester);

      expect(text('Use $_shownMoved'), findsOneWidget, reason: 'asked again');
      expect(
        movedRequests(),
        afterFirst,
        reason: 'nothing sent before the answer',
      );
      await useIt(tester);
      expect(movedRequests(), greaterThan(afterFirst));
    });

    testWidgets('the_new_address_only_ever_sees_plain_discovery_requests', (
      tester,
    ) async {
      await pump(tester);
      await askAgain(tester);
      await tester.tap(text('Use $_shownMoved'));
      await settle(
        tester,
        done: () =>
            text('Sign in to ${shownAddress(Uri.parse(_moved))}')
                .evaluate()
                .isNotEmpty,
      );

      final toMoved = sent.where((r) => r.url.origin == _moved).toList();
      expect(toMoved, isNotEmpty);
      for (final request in toMoved) {
        expect(request.method, 'GET');
        expect(
          request.url.path,
          anyOf('/.well-known/stube', '/.well-known/openid-configuration'),
        );
        expect(request.url.hasQuery, isFalse);
        expect(
          request.headers.keys.map((k) => k.toLowerCase()),
          isNot(anyOf(contains('authorization'), contains('cookie'))),
          reason: 'no credentials before the person signs in there',
        );
      }
    });

    group('the server the person chose to follow', () {
      File selectionFile() => File('${phone.accounts.path}/selection.json');
      Map<String, Object?> stored() =>
          jsonDecode(selectionFile().readAsStringSync())
              as Map<String, Object?>;

      Future<void> useMoved(WidgetTester tester) async {
        await tester.tap(text('Use $_shownMoved'));
        await settle(
          tester,
          done: () =>
              text('Sign in to ${shownAddress(Uri.parse(_moved))}')
                  .evaluate()
                  .isNotEmpty ||
              find.textContaining("Couldn't save").evaluate().isNotEmpty,
        );
      }

      testWidgets('using_it_remembers_it_and_keeps_the_selected_account', (
        tester,
      ) async {
        phone.accounts.createSync(recursive: true);
        selectionFile().writeAsStringSync(
          jsonEncode({'account': 'kept-key', 'pendingServer': null}),
        );
        await pump(tester);
        await askAgain(tester);

        await useMoved(tester);
        await elapse(tester);

        expect(
          text('Sign in to ${shownAddress(Uri.parse(_moved))}'),
          findsOneWidget,
        );
        expect(stored(), {'account': 'kept-key', 'pendingServer': _moved});
        expect(
          find.text("Don't follow ${shownAddress(Uri.parse(_moved))}"),
          findsOneWidget,
          reason: 'a way out exists from the first moment',
        );
        expect(text('Use a different address'), findsOneWidget);
      });

      testWidgets('keeping_the_old_one_writes_no_selection', (tester) async {
        await pump(tester);
        await askAgain(tester);

        await tester.tap(text('Keep $shownHome'));
        await settle(tester);
        await elapse(tester);

        expect(selectionFile().existsSync(), isFalse);
      });

      testWidgets('a_failed_save_says_so_and_asking_again_can_finish_it', (
        tester,
      ) async {
        var writes = 0;
        await pump(
          tester,
          write: (file, contents) async {
            if (writes++ == 0) {
              throw FileSystemException('SENTINEL');
            }
            await writeSelectionFile(file, contents);
          },
        );
        await askAgain(tester);

        await useMoved(tester);

        expect(
          text("Couldn't save $_shownMoved on this iPhone. Try again."),
          findsOneWidget,
        );
        expect(retry(), findsOneWidget);
        expect(selectionFile().existsSync(), isFalse);
        expect(logged, ['selection_write_failed']);

        await askAgain(tester);
        await useMoved(tester);
        await elapse(tester);

        expect(
          text('Sign in to ${shownAddress(Uri.parse(_moved))}'),
          findsOneWidget,
        );
        expect(stored()['pendingServer'], _moved);
      });

      testWidgets('the_step_does_not_say_its_heading_twice', (tester) async {
        await pump(tester);
        await askAgain(tester);
        await useMoved(tester);
        await elapse(tester);

        await tester.pumpWidget(const SizedBox());
        await tester.pumpWidget(
          StubeApp(
            httpClient: network(),
            openStorage: phone.open,
            secrets: phone.secrets,
            lockTimeout: const Duration(milliseconds: 200),
          ),
        );
        await settle(tester);

        expect(
          text('Sign in to ${shownAddress(Uri.parse(_moved))}'),
          findsOneWidget,
        );
        expect(text('You chose to follow this server.'), findsOneWidget);
      });
    });
  });

  group('a server this phone cannot write down', () {
    /// The servers file turns into a folder, so the next save of the list fails.
    Future<void> breakServersFile(WidgetTester tester) =>
        real(tester, () async {
          final file = File('${phone.root.path}/servers.json');
          await file.delete();
          await Directory(file.path).create();
        });

    Future<void> repairServersFile(WidgetTester tester) =>
        real(tester, () async {
          await Directory('${phone.root.path}/servers.json').delete();
          await FileServerStorage(File('${phone.root.path}/servers.json'))
              .save([uncheckedServer(home)]);
        });

    Future<List<Server>> savedServers(WidgetTester tester) => real(
      tester,
      () => FileServerStorage(File('${phone.root.path}/servers.json')).load(),
    );

    testWidgets(
      'an_answer_that_cannot_be_saved_says_so_and_a_later_try_works',
      (tester) async {
        claim = home;
        await pump(tester);
        await breakServersFile(tester);

        await tester.tap(retry());
        await settle(
          tester,
          done: () =>
              find.textContaining("Couldn't save").evaluate().isNotEmpty,
        );

        expect(
          text("Couldn't save $shownHome on this iPhone. Try again."),
          findsOneWidget,
        );
        expect(find.textContaining('SENTINEL'), findsNothing);
        expect(retry(), findsOneWidget);
        expect(text('Use a different address'), findsOneWidget);

        await repairServersFile(tester);
        await tester.tap(retry());
        await settle(
          tester,
          done: () => find.textContaining("Couldn't").evaluate().isEmpty,
        );

        // The message goes with the tap, before the answer is on disk.
        var saved = await savedServers(tester);
        for (var i = 0; i < 100 && saved.single.metadata == null; i++) {
          await elapse(tester);
          saved = await savedServers(tester);
        }

        expect(find.textContaining("Couldn't"), findsNothing);
        expect(saved.single.origin, Uri.parse(home));
        expect(saved.single.metadata, isNotNull, reason: 'checked at last');
      },
    );

    testWidgets('a_switch_that_cannot_be_saved_says_so_and_changes_nothing', (
      tester,
    ) async {
      claim = '$_moved/invite/abc?token=SECRET';
      await pump(tester);
      await askAgain(tester);
      final before = accountState();
      await breakServersFile(tester);

      await tester.tap(text('Use $_shownMoved'));
      await settle(
        tester,
        done: () => find.textContaining("Couldn't save").evaluate().isNotEmpty,
      );
      await elapse(tester);

      expect(
        text("Couldn't save $_shownMoved on this iPhone. Try again."),
        findsOneWidget,
      );
      expect(retry(), findsOneWidget);
      expect(text('Use a different address'), findsOneWidget);
      expect(find.textContaining('SENTINEL'), findsNothing);
      expect(find.textContaining('invite'), findsNothing);
      expect(find.textContaining('SECRET'), findsNothing);
      expect(accountState(), before, reason: 'no account was moved');
      expect(
        File('${phone.accounts.path}/selection.json').existsSync(),
        isFalse,
        reason: 'nothing is followed that was not saved',
      );

      await repairServersFile(tester);
      await askAgain(tester);
      await tester.tap(text('Use $_shownMoved'));
      await settle(
        tester,
        done: () =>
            text('Sign in to ${shownAddress(Uri.parse(_moved))}')
                .evaluate()
                .isNotEmpty,
      );

      expect(
        text('Sign in to ${shownAddress(Uri.parse(_moved))}'),
        findsOneWidget,
      );
      final saved = await savedServers(tester);
      expect(saved.map((s) => s.origin.toString()), contains(_moved));
    });
  });

  group('every Try again page asks once per tap', () {
    int discoveries() => asked
        .where((u) => u.origin == home && u.path == '/.well-known/stube')
        .length;

    Future<void> keep(WidgetTester tester) async {
      await tester.tap(text('Keep $shownHome'));
      await settle(
        tester,
        done: () => find.textContaining('Kept').evaluate().isNotEmpty,
      );
    }

    Future<void> useIt(WidgetTester tester) async {
      await tester.tap(text('Use $_shownMoved'));
      await settle(
        tester,
        done: () => find.textContaining('Use $_shownMoved').evaluate().isEmpty,
      );
      await elapse(tester);
    }

    /// How each page is reached from the first Try again page, and what it says.
    final pages =
        <String, (Future<void> Function(WidgetTester) reach, String says)>{};
    pages['unchecked'] = (
      (tester) async {},
      "Couldn't check $shownHome right now. Try again.",
    );

    for (final entry in <String, (_Moved, String)>{
      'moved_not_a_stube_server': (
        _Moved.notStube,
        "$_shownMoved didn't answer like a Stube server, so nothing changed.",
      ),
      'moved_unreachable': (
        _Moved.unavailable,
        "Couldn't reach $_shownMoved. Check your connection and try again.",
      ),
    }.entries) {
      pages[entry.key] = (
        (tester) async {
          moved = entry.value.$1;
          await askAgain(tester);
          await useIt(tester);
        },
        entry.value.$2,
      );
    }
    pages['kept'] = (
      (tester) async {
        await askAgain(tester);
        await keep(tester);
      },
      'Kept $shownHome. Try again to check it, or use a different address.',
    );

    for (final entry in pages.entries) {
      testWidgets('${entry.key}_checks_once_for_each_tap', (tester) async {
        await pump(tester);
        final (reach, says) = entry.value;
        await reach(tester);
        expect(find.textContaining(says), findsOneWidget);

        for (var tap = 1; tap <= 2; tap++) {
          asked.clear();
          await tester.tap(retry());
          await settle(
            tester,
            done: () => text('Use $_shownMoved').evaluate().isNotEmpty,
          );
          expect(
            discoveries(),
            1,
            reason: 'tap $tap asks the saved server once',
          );
          expect(movedRequests(), 0, reason: 'nothing goes there before "Use"');
          await keep(tester);
          expect(
            find.textContaining('Kept'),
            findsOneWidget,
            reason: 'tap $tap ends on a page with a way forward',
          );
        }
      });
    }
  });
}
