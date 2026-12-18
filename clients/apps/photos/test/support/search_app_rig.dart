import 'dart:convert';

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:photos/app_root.dart';
import 'package:photos/main.dart';

import 'app_fixture.dart';

/// The real signed-in app over a synthetic server whose discovery, Library and search answers a
/// test controls: the real Library read, the real coordinator and the real registry.
class SearchApp {
  SearchApp(this.tester, this.phone);

  final WidgetTester tester;
  final Phone phone;
  final asked = <http.Request>[];
  var clock = DateTime.now().toUtc();

  /// The `search.source_types` the server's discovery lists; null leaves `search` out.
  List<Object?>? sources = const ['photos/asset'];

  /// Answers the next discovery requests, in order, before the default document.
  final nextDiscovery = <Future<http.Response> Function()>[];

  /// Answers a search request.
  http.Response Function(http.Request request) onSearch = (_) => _json({
    'facets': <Object?>[],
    'facets_exact': true,
    'items': <Object?>[],
  });

  static const buckets = '/api/photos/v1/timeline/buckets';

  static final _claims = base64Url
      .encode(
        utf8.encode(
          jsonEncode({
            'sub': subject,
            'sid': 'session-1',
            'hh': 'stube:identity:household:h1',
          }),
        ),
      )
      .replaceAll('=', '');

  static http.Response _json(Object body, [int status = 200]) => http.Response(
    jsonEncode(body),
    status,
    headers: {'content-type': 'application/json'},
  );

  int get discoveryRequests =>
      asked.where((r) => r.url.path == '/.well-known/stube').length;

  Iterable<http.Request> get searches =>
      asked.where((r) => r.url.path == '/api/v1/search');

  AppRootState get root =>
      tester.state<AppRootState>(find.byType(AppRoot, skipOffstage: false));

  Future<void> open() async {
    await real(tester, phone.seed);
    await tester.pumpWidget(
      StubeApp(
        httpClient: MockClient((request) async {
          asked.add(request);
          switch (request.url.path) {
            case '/oauth/token':
              return _json({
                'access_token': 'e30.$_claims.sig',
                'refresh_token': refreshToken,
                'token_type': 'Bearer',
                'expires_in': 3600,
                'scope': 'openid offline_access core:read photos:read',
              });
            case '/.well-known/stube':
              if (nextDiscovery.isNotEmpty) return nextDiscovery.removeAt(0)();
              return _json({
                'name': 'Home',
                'version': '0.1.0',
                'modules': const <Object?>[],
                'links': {
                  'openid-configuration':
                      '$home/.well-known/openid-configuration',
                },
                if (sources != null) 'search': {'source_types': sources},
              });
            case buckets:
              return _json({'buckets': const <Object?>[]});
            case '/api/v1/search':
              return onSearch(request);
          }
          return http.Response('', 404);
        }),
        openStorage: phone.open,
        secrets: phone.secrets,
        lockTimeout: const Duration(milliseconds: 200),
        now: () => clock,
      ),
    );
    await settle(
      tester,
      done: () =>
          find.byTooltip('Account').evaluate().isNotEmpty &&
          find.text('Loading your library').evaluate().isEmpty,
    );
    await elapse(tester);
  }

  Future<void> foreground() async {
    clock = clock.add(const Duration(seconds: 5));
    for (final state in [
      AppLifecycleState.inactive,
      AppLifecycleState.hidden,
      AppLifecycleState.paused,
      AppLifecycleState.hidden,
      AppLifecycleState.inactive,
      AppLifecycleState.resumed,
    ]) {
      tester.binding.handleAppLifecycleStateChanged(state);
    }
    await tester.pump();
    await elapse(tester);
  }
}
