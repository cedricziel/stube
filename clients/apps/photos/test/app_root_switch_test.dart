import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/main.dart';
import 'package:stube_core/stube_core.dart';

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

void main() {
  late Phone phone;
  late List<Uri> asked;
  var movedAnswers = true;
  Completer<void>? gate;
  final runner = ExclusionRunner();

  setUp(() async {
    phone = await Phone.create();
    asked = [];
    movedAnswers = true;
    gate = null;
  });
  tearDown(() => phone.dispose());

  /// The saved server says it lives at [_moved]; [_moved] answers while [movedAnswers].
  http.Client network() => MockClient((request) async {
    asked.add(request.url);
    await gate?.future;
    final origin = request.url.origin;
    if (origin == _moved && !movedAnswers) {
      return http.Response('SENTINEL /data/user/0/secret.json', 404);
    }
    return switch (request.url.path) {
      '/.well-known/stube' => _json(
        _discovery(origin, publicUrl: origin == home ? _moved : null),
      ),
      '/.well-known/openid-configuration' => _json(_openId(origin)),
      _ => http.Response('', 404),
    };
  });

  int movedRequests() => asked.where((u) => u.origin == _moved).length;
  int homeRequests() => asked.where((u) => u.origin == home).length;

  /// An account at [home] whose server was saved but never confirmed, on a phone that grants.
  Future<void> pump(WidgetTester tester) async {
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
      ),
    );
    await settle(tester);
  }

  Finder text(String value) => find.text(value);
  Finder retry() => find.widgetWithText(FilledButton, 'Try again');

  Future<void> askAgain(WidgetTester tester) async {
    await tester.tap(retry());
    await settle(tester, done: () => text('Use $_moved').evaluate().isNotEmpty);
  }

  /// Everything the old account keeps: its record, its folder and its secrets.
  Map<String, String> accountState() => {
    for (final e in phone.files().entries)
      if (!e.key.endsWith('servers.json')) e.key: e.value,
    for (final e in phone.secrets.values.entries) 'secret:${e.key}': e.value,
  };

  group('a saved server that says it moved', () {
    testWidgets('asks_before_going_anywhere_and_shows_both_addresses', (
      tester,
    ) async {
      await pump(tester);

      await askAgain(tester);

      expect(text(home), findsOneWidget);
      expect(text(_moved), findsOneWidget);
      expect(text('Use $_moved'), findsOneWidget);
      expect(text('Keep $home'), findsOneWidget);
      expect(
        text(
          "$home says it's now at $_moved. Only continue if you expect this.",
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
        find.widgetWithText(FilledButton, 'Use $_moved'),
        find.widgetWithText(TextButton, 'Keep $home'),
      ]) {
        expect(
          tester.getSize(button).height,
          greaterThanOrEqualTo(kMinInteractiveDimension),
        );
      }
    });

    testWidgets('using_it_saves_the_new_server_and_moves_nothing', (
      tester,
    ) async {
      await pump(tester);
      final before = accountState();
      await askAgain(tester);

      await tester.tap(text('Use $_moved'));
      await settle(
        tester,
        done: () => text('Sign in to $_moved').evaluate().isNotEmpty,
      );

      expect(text('Sign in to $_moved'), findsOneWidget);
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
      await tester.tap(text('Use $_moved'));
      await settle(
        tester,
        done: () => text('Sign in to $_moved').evaluate().isNotEmpty,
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
        text("Couldn't check $home right now. Try again."),
        findsOneWidget,
      );
    });

    testWidgets('keeping_the_old_one_saves_and_contacts_nothing', (
      tester,
    ) async {
      await pump(tester);
      final files = phone.files();
      final secrets = accountState();
      await askAgain(tester);
      final checks = runner.checks;

      await tester.tap(text('Keep $home'));
      await settle(tester);
      await tester.pump(const Duration(seconds: 10));

      expect(
        text("Couldn't check $home right now. Try again."),
        findsOneWidget,
      );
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
      await tester.tap(text('Keep $home'));
      await settle(tester);

      await askAgain(tester);
      expect(homeRequests(), 2);
      await tester.tap(text('Keep $home'));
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

      await tester.tap(text('Use $_moved'));
      await tester.tap(text('Use $_moved'), warnIfMissed: false);
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 100)),
      );
      await tester.pump();
      gate!.complete();
      await settle(
        tester,
        done: () => text('Sign in to $_moved').evaluate().isNotEmpty,
      );

      expect(
        asked.where(
          (u) => u.origin == _moved && u.path == '/.well-known/stube',
        ),
        hasLength(1),
      );
      expect(tester.takeException(), isNull);
      expect(text('Sign in to $_moved'), findsOneWidget);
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
        done: () => text('Use $_moved').evaluate().isNotEmpty,
      );
      expect(homeRequests(), 1);
    });

    testWidgets('a_new_address_that_cannot_be_used_leaves_a_way_out', (
      tester,
    ) async {
      await pump(tester);
      movedAnswers = false;
      final files = phone.files();
      await askAgain(tester);

      await tester.tap(text('Use $_moved'));
      await settle(tester);

      expect(
        find.textContaining("Couldn't switch $home to $_moved"),
        findsOneWidget,
      );
      expect(retry(), findsOneWidget);
      expect(text('Use a different address'), findsOneWidget);
      expect(phone.files(), files, reason: 'nothing saved');
    });
  });
}
