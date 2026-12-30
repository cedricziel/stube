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

const _plain = 'http://home.example.org';

/// Text no message may ever show: it stands for an exception message, a response body, a path.
const _secret =
    'SENTINEL /data/user/0/stube/secret.json 500 Internal Server Error';

/// Answers what the saved server's address answers, and records every request.
class _Net {
  _Net(this.answer);

  final Future<http.Response> Function(Uri url) answer;
  final asked = <Uri>[];

  /// Holds every answer back until it completes, to keep a request in flight.
  Completer<void>? gate;

  http.Client get client => MockClient((request) async {
    asked.add(request.url);
    await gate?.future;
    return answer(request.url);
  });
}

http.Response _json(Object body) => http.Response(
  jsonEncode(body),
  200,
  headers: {'content-type': 'application/json'},
);

Map<String, Object?> _discovery() => {
  'name': 'Home',
  'version': '0.1.0',
  'modules': const <Object?>[],
  'links': {'openid-configuration': '$home/.well-known/openid-configuration'},
};

Map<String, Object?> get _openId => {
  'issuer': home,
  'authorization_endpoint': '$home/oauth/authorize',
  'token_endpoint': '$home/oauth/token',
  'jwks_uri': '$home/.well-known/jwks.json',
};

final shownHome = home.replaceFirst('https://', '');

void main() {
  late Phone phone;

  setUp(() async => phone = await Phone.create());
  tearDown(() => phone.dispose());

  /// Opens the app over an account on a saved server that was never confirmed.
  Future<void> pump(
    WidgetTester tester,
    _Net net, {
    String origin = home,
  }) async {
    await real(tester, () async {
      await phone.seed(servers: [uncheckedServer(origin)], signIn: false);
      await phone.sessions().adopt(serverAt(origin), signedIn());
    });
    await tester.pumpWidget(
      StubeApp(
        httpClient: net.client,
        openStorage: phone.open,
        secrets: phone.secrets,
        lockTimeout: const Duration(milliseconds: 200),
      ),
    );
    await settle(tester);
  }

  Finder text(String value) => find.text(value);
  Finder retry() => find.widgetWithText(FilledButton, 'Try again');
  Finder exit() => find.text('Use a different address');

  Future<void> tapRetry(WidgetTester tester) async {
    await tester.tap(retry());
    await settle(tester);
  }

  group('an unchecked server, before any retry', () {
    testWidgets('offers_both_ways_out_from_the_first_render', (tester) async {
      final net = _Net((_) async => http.Response('', 503));
      await pump(tester, net);

      expect(
        text("Couldn't check $shownHome right now. Try again."),
        findsOneWidget,
      );
      expect(retry(), findsOneWidget);
      expect(exit(), findsOneWidget);
      expect(net.asked, isEmpty, reason: 'showing it asks nothing');
      final leave = find.widgetWithText(TextButton, 'Use a different address');
      for (final button in [retry(), leave]) {
        expect(
          tester.getSize(button).height,
          greaterThanOrEqualTo(kMinInteractiveDimension),
        );
      }
      final semantics = tester.getSemantics(leave);
      expect(semantics.label, 'Use a different address');
      expect(semantics.flagsCollection.isButton, isTrue);
    });

    testWidgets('use_a_different_address_opens_the_address_screen', (
      tester,
    ) async {
      await pump(tester, _Net((_) async => http.Response('', 503)));

      await tester.tap(exit());
      await tester.pumpAndSettle();

      expect(text('Find your Stube'), findsOneWidget);
    });
  });

  group('what a retry finds', () {
    // The server's answer, the copy, and whether Try again is still offered.
    final cases =
        <(String, Future<http.Response> Function(Uri), String, String, bool)>[
          (
            'not_a_stube_server',
            (_) async => http.Response(_secret, 404),
            home,
            "$shownHome didn't answer like a Stube server. If you're on a public "
                'Wi-Fi or behind a proxy, sign in to the network and try again, '
                'or use a different address.',
            true,
          ),
          (
            'sign_in_setup_invalid',
            (url) async => url.path == '/.well-known/stube'
                ? _json(_discovery())
                : http.Response(_secret, 404),
            home,
            "$shownHome's sign-in setup didn't look right just now. Try again, or "
                'use a different address.',
            true,
          ),
          (
            'could_not_be_saved',
            (url) async {
              // The answer is good, but the phone then cannot write the server list.
              final file = File('${phone.root.path}/servers.json');
              if (file.existsSync()) {
                file.deleteSync();
                Directory(file.path).createSync();
              }
              return url.path == '/.well-known/stube'
                  ? _json(_discovery())
                  : _json(_openId);
            },
            home,
            "Couldn't save $shownHome on this phone. Try again.",
            true,
          ),
          (
            'not_secure',
            (_) async => http.Response('', 200),
            _plain,
            "$_plain isn't secure, so the app won't use it.",
            false,
          ),
          (
            'unavailable_5xx',
            (_) async => http.Response(_secret, 503),
            home,
            "Couldn't reach $shownHome. Check your connection and try again.",
            true,
          ),
          (
            'connection_failed',
            (_) async => throw http.ClientException(_secret),
            home,
            "Couldn't reach $shownHome. Check your connection and try again.",
            true,
          ),
          (
            'something_unexpected',
            (_) async => throw StateError(_secret),
            home,
            "Couldn't reach $shownHome. Check your connection and try again.",
            true,
          ),
        ];

    for (final (name, answer, origin, copy, again) in cases) {
      testWidgets(name, (tester) async {
        final net = _Net(answer);
        await pump(tester, net, origin: origin);

        await tapRetry(tester);
        await tester.pump(const Duration(seconds: 10));

        expect(text(copy), findsOneWidget);
        expect(find.textContaining('SENTINEL'), findsNothing);
        expect(find.textContaining('Exception'), findsNothing);
        expect(find.textContaining('/data/'), findsNothing);
        expect(exit(), findsOneWidget);
        expect(find.text('Try again'), again ? findsOneWidget : findsNothing);
        expect(
          net.asked.where((u) => u.host == Uri.parse(origin).host),
          hasLength(origin == _plain ? 0 : _requestsFor(name)),
          reason: 'one tap, one check, no check on its own',
        );
        if (!again) {
          expect(
            tester
                .widget<FilledButton>(
                  find.widgetWithText(FilledButton, 'Use a different address'),
                )
                .onPressed,
            isNotNull,
            reason: 'the way out is the primary action',
          );
        }
      });
    }

    test('every_rejection_has_a_case', () {
      final covered = {
        AddServerProblem.notAStubeServer,
        AddServerProblem.signInConfigurationInvalid,
        AddServerProblem.httpsRequired,
        AddServerProblem.unreachable,
        AddServerProblem.storageFailed,
      };
      expect(covered, AddServerProblem.values.toSet());
    });

    testWidgets('after_a_temporary_failure_each_tap_checks_once', (
      tester,
    ) async {
      final net = _Net((_) async => http.Response('', 503));
      await pump(tester, net);

      await tapRetry(tester);
      expect(net.asked, hasLength(1));
      await tapRetry(tester);
      expect(net.asked, hasLength(2));
      await tester.pump(const Duration(seconds: 10));
      expect(net.asked, hasLength(2));
    });

    testWidgets('a_second_tap_while_a_retry_is_in_flight_asks_nothing', (
      tester,
    ) async {
      final net = _Net((_) async => http.Response('', 503));
      await pump(tester, net);
      net.gate = Completer<void>();

      await tester.tap(retry());
      await tester.tap(retry(), warnIfMissed: false);
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 100)),
      );
      await tester.pump();

      expect(net.asked, hasLength(1));
      expect(retry(), findsNothing, reason: 'nothing to tap while it runs');
      net.gate!.complete();
      await settle(tester);
      expect(net.asked, hasLength(1));
      expect(retry(), findsOneWidget);
    });

    testWidgets('a_good_answer_refreshes_the_server_and_routes_on', (
      tester,
    ) async {
      final net = _Net(
        (url) async => switch (url.path) {
          '/.well-known/stube' => _json(_discovery()),
          '/.well-known/openid-configuration' => _json(_openId),
          _ => http.Response('', 404),
        },
      );
      await pump(tester, net);

      await tapRetry(tester);

      expect(find.bySemanticsLabel('Account, Alex'), findsOneWidget);
      expect(net.asked.map((u) => u.path), contains('/.well-known/stube'));
    });
  });
}

/// The requests one retry makes to the saved address.
int _requestsFor(String name) => switch (name) {
  'sign_in_setup_invalid' || 'could_not_be_saved' => 2,
  _ => 1,
};
