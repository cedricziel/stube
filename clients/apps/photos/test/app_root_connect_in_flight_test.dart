import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/app_root.dart';
import 'package:photos/main.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart' show shownAddress;

import 'support/app_fixture.dart';

const _second = 'https://second.example.org';
const _third = 'https://third.example.org';

/// Sessions whose restore answers what the test scripts.
class _Scripted extends AccountSessions {
  _Scripted(this.result, Directory base, SecretStore secrets)
    : super(
        base: base,
        secrets: secrets,
        hooks: const AccountSignOutHooks.none(),
      );

  final RestoreResult result;

  @override
  Future<RestoreResult> restore(List<Server> servers) async => result;
}

/// Serves the servers in [origins]; every request to [held] waits for [gate].
http.Client _network(
  Iterable<String> origins, {
  String? held,
  Completer<void>? gate,
}) => MockClient((request) async {
  final origin = request.url.origin;
  if (origin == held) {
    await gate?.future;
  }
  if (!origins.contains(origin)) {
    return http.Response('', 404);
  }
  final body = switch (request.url.path) {
    '/.well-known/stube' => {
      'name': 'Server',
      'version': '0.1.0',
      'modules': const <Object?>[],
      'links': {
        'openid-configuration': '$origin/.well-known/openid-configuration',
      },
    },
    '/.well-known/openid-configuration' => {
      'issuer': origin,
      'authorization_endpoint': '$origin/oauth/authorize',
      'token_endpoint': '$origin/oauth/token',
      'jwks_uri': '$origin/.well-known/jwks.json',
    },
    _ => null,
  };
  return body == null
      ? http.Response('', 404)
      : http.Response(
          jsonEncode(body),
          200,
          headers: {'content-type': 'application/json'},
        );
});

final _shownSecond = _second.replaceFirst('https://', '');

void main() {
  late Phone phone;

  setUp(() async => phone = await Phone.create());
  tearDown(() => phone.dispose());

  File selectionFile() => File('${phone.accounts.path}/selection.json');
  Map<String, Object?> stored() =>
      jsonDecode(selectionFile().readAsStringSync()) as Map<String, Object?>;

  /// An account at [_second] is live; the person chose to follow [_second], which is saved.
  Future<void> pump(WidgetTester tester, http.Client network) async {
    final alex = await real(tester, () async {
      await phone.seed(
        servers: [serverAt(home), serverAt(_second)],
        signIn: false,
      );
      final result = await phone.sessions().adopt(
        serverAt(_second),
        signedIn(
          account: 'stube:identity:account:alex',
          name: 'Alex',
          sid: 'sid-alex',
        ),
      );
      return (result as SessionAdopted).session;
    });
    selectionFile().writeAsStringSync(
      jsonEncode({'account': null, 'pendingServer': _second}),
    );
    await tester.pumpWidget(
      StubeApp(
        httpClient: network,
        openStorage: phone.open,
        secrets: phone.secrets,
        lockTimeout: const Duration(milliseconds: 200),
        createSessions: (base) =>
            _Scripted(RestoreResult(sessions: [alex]), base, phone.secrets),
      ),
    );
    await settle(tester);
  }

  Finder text(String value) => find.text(value);
  Finder button(String label) => find.widgetWithText(TextButton, label);
  Finder back() => find.byTooltip('Back');
  Finder backButton() => find.descendant(
    of: find.byType(AppBar),
    matching: find.byType(IconButton),
  );

  Future<void> until(WidgetTester tester, String shown) => settle(
    tester,
    done: () => find.textContaining(shown).evaluate().isNotEmpty,
  );

  /// Opens the address page from the pending sign-in step and starts connecting to [address].
  Future<void> startConnecting(WidgetTester tester, String address) async {
    await tester.tap(button('Use a different address'));
    await settle(
      tester,
      done: () => text('Find your Stube').evaluate().isNotEmpty,
    );
    await tester.enterText(find.byType(TextField), address);
    await tester.pump();
    await tester.tap(find.widgetWithText(FilledButton, 'Connect'));
    await tester.pump();
  }

  group('going back while a server is being added', () {
    for (final system in [false, true]) {
      final how = system ? 'system_back' : 'visible_back';

      testWidgets('${how}_waits_and_the_saved_server_is_handled', (
        tester,
      ) async {
        final gate = Completer<void>();
        await pump(
          tester,
          _network([_second, _third], held: _third, gate: gate),
        );
        await startConnecting(tester, _third);
        expect(text('Connecting…'), findsOneWidget);
        expect(
          tester.widget<IconButton>(backButton()).onPressed,
          isNull,
          reason: 'Back looks and acts disabled while the save runs',
        );

        if (system) {
          await tester.binding.handlePopRoute();
        } else {
          await tester.tap(back(), warnIfMissed: false);
        }
        await tester.pump();

        expect(
          text('Find your Stube'),
          findsOneWidget,
          reason: 'did not leave',
        );
        expect(text('Connecting…'), findsOneWidget);
        expect(stored()['pendingServer'], _second, reason: 'nothing moved yet');

        gate.complete();
        await until(tester, 'Found');
        await settle(tester, done: () => stored()['pendingServer'] == null);

        expect(text(shownAddress(Uri.parse(_third))), findsOneWidget);
        expect(stored(), {'account': null, 'pendingServer': null});
        final saved = await real(
          tester,
          () =>
              FileServerStorage(File('${phone.root.path}/servers.json')).load(),
        );
        expect(saved.map((s) => s.origin.toString()), contains(_third));
      });

      testWidgets('${how}_waits_and_a_refused_server_changes_nothing', (
        tester,
      ) async {
        final gate = Completer<void>();
        await pump(tester, _network([_second], held: _third, gate: gate));
        await startConnecting(tester, _third);

        if (system) {
          await tester.binding.handlePopRoute();
        } else {
          await tester.tap(back(), warnIfMissed: false);
        }
        await tester.pump();
        expect(
          text('Find your Stube'),
          findsOneWidget,
          reason: 'did not leave',
        );

        gate.complete();
        await until(tester, 'No Stube server answered');

        expect(text('Find your Stube'), findsOneWidget);
        expect(stored()['pendingServer'], _second, reason: 'still followed');
        expect(
          tester.widget<IconButton>(backButton()).onPressed,
          isNotNull,
          reason: 'Back works again once the request is over',
        );

        await tester.tap(back());
        await settle(
          tester,
          done: () =>
              text('Sign in to ${shownAddress(Uri.parse(_second))}')
                  .evaluate()
                  .isNotEmpty,
        );
        expect(
          text('Sign in to ${shownAddress(Uri.parse(_second))}'),
          findsOneWidget,
        );
      });
    }
  });

  group('the address typed on the address page', () {
    testWidgets('after_a_save_the_field_and_the_kept_draft_agree', (
      tester,
    ) async {
      await pump(tester, _network([_second, _third]));
      await startConnecting(tester, _third);
      await until(tester, 'Found');

      await tester.tap(find.text('Use a different address'));
      await tester.pump();
      expect(
        tester.widget<TextField>(find.byType(TextField)).controller!.text,
        isEmpty,
        reason: 'a saved address is not left in the field',
      );

      await tester.tap(back());
      await settle(
        tester,
        done: () =>
            text('Sign in to ${shownAddress(Uri.parse(_second))}')
                .evaluate()
                .isNotEmpty ||
            find.bySemanticsLabel('Account, Alex').evaluate().isNotEmpty,
      );
      await tester.tap(button('Use a different address'));
      await tester.pump();

      expect(
        tester.widget<TextField>(find.byType(TextField)).controller!.text,
        isEmpty,
        reason: 'and the draft that comes back is empty too',
      );
    });

    testWidgets('opening_an_account_lets_the_draft_go', (tester) async {
      await pump(tester, _network([_second]));
      await tester.tap(button('Use a different address'));
      await settle(
        tester,
        done: () => text('Find your Stube').evaluate().isNotEmpty,
      );
      await tester.enterText(find.byType(TextField), 'https://typed.example');
      await tester.pump();
      AppRootState root() => tester.state<AppRootState>(find.byType(AppRoot));
      expect(root().addressDraft, 'https://typed.example');

      await tester.tap(back());
      await settle(
        tester,
        done: () =>
            text('Sign in to ${shownAddress(Uri.parse(_second))}')
                .evaluate()
                .isNotEmpty,
      );
      expect(
        root().addressDraft,
        'https://typed.example',
        reason: 'going back is not a change of person',
      );
      await tester.tap(
        button('Open Alex (already signed in on $_shownSecond)'),
      );
      await elapse(tester);

      expect(find.bySemanticsLabel('Account, Alex'), findsOneWidget);
      expect(root().addressDraft, isEmpty);
    });
  });

  group('after going back', () {
    testWidgets('the_page_reads_out_and_holds_focus_at_its_heading', (
      tester,
    ) async {
      await pump(tester, _network([_second]));
      await tester.tap(button('Use a different address'));
      await settle(
        tester,
        done: () => text('Find your Stube').evaluate().isNotEmpty,
      );

      await tester.tap(back());
      await settle(
        tester,
        done: () =>
            text('Sign in to ${shownAddress(Uri.parse(_second))}')
                .evaluate()
                .isNotEmpty,
      );

      final focused = FocusManager.instance.primaryFocus!.context!;
      expect(
        find.descendant(
          of: find.byElementPredicate((e) => e == focused),
          matching: text('Sign in to ${shownAddress(Uri.parse(_second))}'),
        ),
        findsOneWidget,
        reason: 'the heading of the page the person returned to has focus',
      );
      expect(
        find.descendant(
          of: find.byElementPredicate((e) => e == focused),
          matching: find.byType(TextButton),
        ),
        findsNothing,
        reason: 'focus is on the heading itself, not on the whole page',
      );
    });
  });
}
