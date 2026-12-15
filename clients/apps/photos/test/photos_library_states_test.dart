import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/photos_library_month_loader.dart';
import 'package:photos/photos_library_screen.dart';
import 'package:photos/photos_library_thumbnail_loader.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/app_fixture.dart';

http.Response _problem(String name, int status) => http.Response(
  jsonEncode({
    'type': 'urn:stube:problem:$name',
    'title': 'Synthetic $name',
    'status': status,
  }),
  status,
  headers: {'content-type': 'application/problem+json'},
);

http.Response _json(Object body) => http.Response(
  jsonEncode(body),
  200,
  headers: {'content-type': 'application/json'},
);

Future<AccountSession> _session(WidgetTester tester, Directory locks) async {
  final server = serverAt(home);
  final tokens = TokenManager.forAccount(
    server: server.origin,
    accountId: subject,
    secrets: FakeSecrets(),
    httpClient: silentNetwork(),
    tokenEndpoint: server.metadata!.tokenEndpoint,
    clientId: 'stube-app-photos',
    lockDirectory: locks,
  );
  await tester.runAsync(
    () => tokens.adopt(
      TokenSet(
        accessToken: accessToken,
        refreshToken: refreshToken,
        expiresAt: DateTime.now().add(const Duration(hours: 1)),
        scopes: const ['photos:read'],
      ),
      SignedInAccount(
        subject: subject,
        sessionId: 'synthetic-session',
        household: 'stube:identity:household:h1',
      ),
      server: server.origin,
    ),
  );
  return AccountSession(
    record: AccountRecord(
      server: Uri.parse(home),
      accountId: subject,
      name: 'Synthetic Alex',
    ),
    server: server,
    tokens: tokens,
  );
}

PhotosLibraryClient _client(AccountSession session, http.Client client) =>
    PhotosLibraryClient(
      session: session,
      httpClient: client,
      isCurrent: () => true,
      refreshGeneration: () => 1,
    );

Widget _library(AccountSession session, http.Client client) => MaterialApp(
  theme: StubeTheme.light(),
  home: Scaffold(
    body: PhotosLibraryScreen(
      session: session,
      createLoader: (active) {
        final library = _client(active, client);
        return PhotosLibraryMonthLoader(
          readBuckets: library.listTimelineBuckets,
          readMonth: (key) => library.getTimelineBucket(key: key),
          isSessionCurrent: () => true,
          refreshGeneration: () => 1,
        );
      },
      isSessionActive: (_) => true,
      createThumbnailLoader: (active, _) {
        final library = _client(active, client);
        return PhotosLibraryThumbnailLoader(
          accountKey: active.record.accountId,
          fetch:
              ({
                required assetId,
                required thumbV,
                required transfer,
                required canSendRequest,
              }) => library.getAssetThumbnail(
                assetId: assetId,
                thumbV: thumbV,
                transfer: transfer,
                canSendRequest: canSendRequest,
              ),
        );
      },
    ),
  ),
);

Future<void> _pump(WidgetTester tester) async {
  for (var i = 0; i < 6; i++) {
    await tester.pump();
  }
}

const _index = '/api/photos/v1/timeline/buckets';

void main() {
  late Directory locks;

  setUp(() async {
    locks = await Directory.systemTemp.createTemp('photos-library-states');
  });

  tearDown(() => locks.delete(recursive: true));

  Future<List<String>> open(
    WidgetTester tester,
    http.Response Function(http.Request request) respond,
  ) async {
    final requests = <String>[];
    final client = MockClient((request) async {
      requests.add(request.url.path);
      return respond(request);
    });
    addTearDown(client.close);
    await tester.pumpWidget(_library(await _session(tester, locks), client));
    expect(find.text('Loading your library'), findsOneWidget);
    await _pump(tester);
    return requests;
  }

  void expectNoActions(WidgetTester tester) {
    expect(find.text('Retry'), findsNothing);
    expect(find.bySubtype<ButtonStyleButton>(), findsNothing);
  }

  testWidgets('photos_library_module_disabled_state', (tester) async {
    final requests = await open(tester, (_) => _problem('not-found', 404));

    expect(find.text('Photos is turned off'), findsOneWidget);
    expect(find.text('No photos yet'), findsNothing);
    expectNoActions(tester);
    expect(requests, [_index]);
  });

  testWidgets('photos_library_forbidden_state_does_not_retry', (tester) async {
    final requests = await open(
      tester,
      (request) => request.url.path == _index
          ? _json({
              'buckets': [
                {'count': 1, 'etag': 'july', 'key': '2026-07'},
              ],
            })
          : _problem('forbidden', 403),
    );

    expect(find.text('No access to Photos'), findsOneWidget);
    expect(find.byType(StubeMediaTile), findsNothing);
    expectNoActions(tester);
    expect(requests, [_index, '$_index/2026-07']);

    await tester.pump(const Duration(minutes: 1));
    expect(requests, hasLength(2));
  });

  testWidgets('photos_library_empty_state_has_no_backup_action', (
    tester,
  ) async {
    final requests = await open(tester, (_) => _json({'buckets': <Object>[]}));

    expect(find.text('No photos yet'), findsOneWidget);
    expectNoActions(tester);
    expect(requests, [_index]);
  });

  testWidgets('photos_library_library_too_large_is_not_empty_or_retryable', (
    tester,
  ) async {
    final requests = await open(
      tester,
      (_) => _problem('photos:library-too-large', 503),
    );

    expect(find.text('Library too large'), findsOneWidget);
    expect(find.text('No photos yet'), findsNothing);
    expect(find.byType(StubeEmptyState), findsNothing);
    expectNoActions(tester);
    expect(requests, [_index]);
  });
}
