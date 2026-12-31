// A server that refuses a fresh token has not ended the sign-in: the person stays signed in and
// is asked to sign in again. Only a sign-in that really ended signs them out.

import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:jose_plus/jose.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/main.dart';
import 'package:photos/signed_in_screen.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/app_fixture.dart';
import 'support/identity_fixture.dart';
import 'support/jpeg_fixtures.dart';

const _albumId = 'stube:photos:album:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4a1';
const _photo = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c401';
const _video = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c402';
const _librarySays = 'Sign in again to view your library.';
const _albumSays = 'Sign in again to view your albums.';
const _dialogTitle = 'Sign in again to view your library';

/// A server that signs people in and serves one album, until told to refuse.
class _Server {
  _Server()
    : identity = FakeServer(JsonWebKey.generate('RS256', keyBitLength: 2048))
        ..browser = browser0 {
    client = MockClient(_answer);
  }

  static final browser0 = FakeBrowser()..answer = FakeBrowser.approveOwn;

  final FakeServer identity;
  late final http.Client client;

  /// Which API requests are refused.
  bool Function(Uri url) refuses = (_) => false;

  /// The server ended the sign-in: a refresh answers `invalid_grant`.
  var ended = false;

  /// Runs before each refusal.
  void Function(Uri url)? onRefused;

  final refused = <String>[];

  Future<http.Response> _answer(http.Request request) async {
    final path = request.url.path;
    if (path == '/oauth/token' &&
        request.bodyFields['grant_type'] == 'refresh_token') {
      if (ended) return _json({'error': 'invalid_grant'}, 400);
      return _json({
        'access_token': accessToken,
        'refresh_token': refreshToken,
        'token_type': 'Bearer',
        'expires_in': 3600,
        'scope': 'openid offline_access core:read core:write',
      });
    }
    if (path.startsWith('/api/') && refuses(request.url)) {
      refused.add(path);
      onRefused?.call(request.url);
      return http.Response(
        jsonEncode({
          'type': 'urn:stube:problem:unauthenticated',
          'title': 'Unauthorized',
          'status': 401,
        }),
        401,
        headers: {'content-type': 'application/problem+json'},
      );
    }
    if (path == '/api/photos/v1/timeline/buckets') {
      return _json({'buckets': <Object>[]});
    }
    if (path == '/api/photos/v1/albums') {
      return _json({
        'items': request.url.queryParameters['shared'] == 'true'
            ? <Object>[]
            : [_album],
        'next_cursor': null,
      });
    }
    if (path.endsWith('/assets') && path.contains('/albums/')) {
      return _json({
        'items': [_asset(_photo, 'photo'), _asset(_video, 'video')],
        'next_cursor': null,
      });
    }
    if (path.contains('/albums/')) {
      return _json({
        ..._album,
        'revision': 1,
        'sort': 'taken_desc',
        'created_at': '2026-01-01T00:00:00Z',
        'audience': {'everyone': false, 'accounts': <Object>[]},
      });
    }
    if (path.endsWith('/members')) {
      return _json({'items': <Object>[], 'next_cursor': null});
    }
    if (path.contains('/thumbnail/')) {
      return http.Response.bytes(jpegBaseline420, 200);
    }
    final copy = http.Request(request.method, request.url)
      ..headers.addAll(request.headers)
      ..bodyBytes = request.bodyBytes;
    return http.Response.fromStream(await identity.client.send(copy));
  }

  static final _album = {
    'count': 2,
    'description': '',
    'id': _albumId,
    'role': 'owner',
    'shared': false,
    'title': 'Summer',
    'updated_at': '2026-01-01T00:00:00Z',
  };

  static Map<String, Object> _asset(String id, String kind) => {
    'archived': false,
    'favourite': false,
    'has_motion': false,
    'id': id,
    'kind': kind,
    'taken_local': '2026-01-01T00:00:00',
    'thumb_v': 'v1',
  };

  static http.Response _json(Object body, [int status = 200]) => http.Response(
    jsonEncode(body),
    status,
    headers: {'content-type': 'application/json'},
  );
}

void main() {
  late Phone phone;
  late _Server server;

  setUp(() async {
    phone = await Phone.create();
    server = _Server();
    _Server.browser0.opened.clear();
  });
  tearDown(() => phone.dispose());

  void phoneSized(WidgetTester tester) {
    tester.view
      ..physicalSize = const Size(1000, 1000)
      ..devicePixelRatio = 1;
    addTearDown(tester.view.reset);
  }

  Future<void> open(WidgetTester tester) async {
    phoneSized(tester);
    await real(tester, () => phone.seed());
    await tester.pumpWidget(
      StubeApp(
        httpClient: server.client,
        openStorage: phone.open,
        secrets: phone.secrets,
        lockTimeout: const Duration(seconds: 2),
        browser: _Server.browser0,
      ),
    );
    await settle(tester);
    await elapse(tester);
  }

  bool shows(String text) => find.text(text).evaluate().isNotEmpty;

  Future<void> until(WidgetTester tester, bool Function() done, String what) =>
      settleOrFail(tester, done: done, what: what);

  Future<void> openAlbum(WidgetTester tester) async {
    await until(tester, () => shows('Albums'), 'the tabs');
    await tester.tap(find.text('Albums').last);
    await until(tester, () => shows('Summer'), 'the album list');
    await tester.tap(find.text('Summer'));
    await until(
      tester,
      () => find.byType(StubeMediaGrid).evaluate().isNotEmpty,
      'the album',
    );
    await elapse(tester);
  }

  Future<void> openItem(WidgetTester tester, String id) async {
    await tester.tap(
      find.byWidgetPredicate((w) => w is StubeMediaTile && w.item.id == id),
    );
    await tester.pump();
  }

  Future<void> cancelSignIn(WidgetTester tester) async {
    await tester.tap(find.byTooltip('Cancel sign-in'));
    await tester.pumpAndSettle();
  }

  AccountSession session(WidgetTester tester) => tester
      .widget<SignedInScreen>(find.byType(SignedInScreen, skipOffstage: false))
      .session;

  void stillSignedIn(WidgetTester tester) {
    expect(find.byType(SignedInScreen, skipOffstage: false), findsOneWidget);
    expect(phone.secrets.values[phone.secretKeyOf(subject)], isNotNull);
  }

  testWidgets('a refused library keeps the person signed in', (tester) async {
    server.refuses = (_) => true;
    await open(tester);
    await until(tester, () => shows(_librarySays), 'the Library to say it');
    await elapse(tester);

    stillSignedIn(tester);
    expect(find.byType(SignInPanel), findsNothing);
    final asked = server.refused.length;
    await elapse(tester);
    expect(server.refused.length, asked, reason: 'nothing asks in a loop');
  });

  for (final (locale, title, says, button, size, scale) in [
    (
      const Locale('en'),
      'Library',
      _librarySays,
      'Sign in again',
      const Size(393, 852),
      1.0,
    ),
    (
      const Locale('de'),
      'Mediathek',
      'Melde dich noch einmal an, um deine Mediathek zu sehen.',
      'Noch einmal anmelden',
      const Size(320, 640),
      2.0,
    ),
  ]) {
    testWidgets('the refused library keeps the inset of its title, $locale at '
        '${size.width.round()} wide', (tester) async {
      tester.platformDispatcher.localesTestValue = [locale];
      tester.platformDispatcher.textScaleFactorTestValue = scale;
      addTearDown(tester.platformDispatcher.clearAllTestValues);
      server.refuses = (_) => true;
      await open(tester);
      tester.view.physicalSize = size;
      await until(tester, () => shows(says), 'the Library to say it');
      await elapse(tester);

      final inset = tester
          .getTopLeft(
            find.descendant(
              of: find.byType(AppBar),
              matching: find.text(title),
            ),
          )
          .dx;
      final message = tester.getRect(find.byType(StubeMessageBlock));
      final signIn = tester.getRect(find.widgetWithText(FilledButton, button));
      expect(message.left, inset);
      expect(message.right, size.width - inset);
      expect(signIn.left, inset);
      expect(signIn.right, lessThanOrEqualTo(size.width - inset));
    });
  }

  testWidgets('a sign-in ended elsewhere signs out at once', (tester) async {
    await open(tester);
    await openAlbum(tester);
    server
      ..refuses = ((_) => true)
      ..ended = true;
    await tester.tap(find.byTooltip('Refresh album contents'));
    await until(
      tester,
      () => find.byType(SignedInScreen).evaluate().isEmpty,
      'the sign-out',
    );

    expect(phone.secrets.values[phone.secretKeyOf(subject)], isNull);
    expect(find.byType(SignInPanel), findsNothing);
    await until(
      tester,
      () => shows(
        'Signed out on this phone. '
        'Choose an account to open or sign in again.',
      ),
      'the sign-in screen to say it',
    );
  });

  testWidgets('a phone that keeps no tokens ends the account', (tester) async {
    await open(tester);
    await openAlbum(tester);
    var refusals = 0;
    server
      ..refuses = ((url) => url.path.endsWith('/assets'))
      // The second refusal is the one after a refresh.
      ..onRefused = (_) {
        if (++refusals > 1) phone.secrets.values.clear();
      };
    await tester.tap(find.byTooltip('Refresh album contents'));
    await until(
      tester,
      () => find.byType(SignedInScreen).evaluate().isEmpty,
      'the sign-out',
    );
  });

  testWidgets(
    'a refused photo asks to sign in, and cancel stays on the album',
    (tester) async {
      await open(tester);
      await openAlbum(tester);
      server.refuses = (url) => url.path.endsWith('/thumbnail/preview');
      await openItem(tester, _photo);
      await until(tester, () => shows(_dialogTitle), 'the sign-in question');
      await cancelSignIn(tester);

      stillSignedIn(tester);
      expect(find.byType(PhotosLibraryStillPreview), findsNothing);
      expect(find.byType(StubeMediaGrid), findsOneWidget);
      expect(find.text(_albumSays), findsOneWidget);
      final button = find.widgetWithText(FilledButton, 'Sign in again');
      expect(
        tester.getRect(find.byType(StubeMediaTile).first).top -
            tester.getRect(button).bottom,
        greaterThanOrEqualTo(
          Theme.of(tester.element(button)).extension<StubeTokens>()!.space4,
        ),
      );

      await tester.tap(button);
      await until(tester, () => shows(_dialogTitle), 'the question again');
    },
  );

  for (final (kind, id) in [('photo', _photo), ('video', _video)]) {
    testWidgets('opening a $kind clears the earlier sign-in message', (
      tester,
    ) async {
      await open(tester);
      await openAlbum(tester);
      server.refuses = (url) => url.path.endsWith('/thumbnail/preview');
      await openItem(tester, _photo);
      await until(tester, () => shows(_dialogTitle), 'the sign-in question');
      await cancelSignIn(tester);
      expect(find.text(_albumSays), findsOneWidget);

      server.refuses = (_) => false;
      await openItem(tester, id);
      await elapse(tester);

      expect(find.text(_albumSays, skipOffstage: false), findsNothing);
      expect(find.byType(SignInPanel), findsNothing);
    });
  }

  testWidgets('a refused video asks to sign in', (tester) async {
    await open(tester);
    await openAlbum(tester);
    server.refuses = (url) => url.path.contains('/assets/');
    await openItem(tester, _video);
    await until(tester, () => shows(_dialogTitle), 'the sign-in question');
    await cancelSignIn(tester);

    stillSignedIn(tester);
  });

  testWidgets('a refused add-photos page asks to sign in', (tester) async {
    await open(tester);
    await openAlbum(tester);
    server.refuses = (url) => url.path.contains('/timeline/');
    await tester.tap(find.byTooltip('Add photos'));
    await until(tester, () => shows('Sign in again'), 'the add page');
    await tester.tap(find.widgetWithText(FilledButton, 'Sign in again'));
    await until(tester, () => shows(_dialogTitle), 'the sign-in question');
    await cancelSignIn(tester);

    stillSignedIn(tester);
    expect(find.text(_librarySays), findsOneWidget);
  });

  testWidgets('a refused album says so and offers the sign-in', (tester) async {
    await open(tester);
    await openAlbum(tester);
    server.refuses = (url) => url.path.endsWith('/assets');
    await tester.tap(find.byTooltip('Refresh album contents'));
    await until(tester, () => shows(_albumSays), 'the album to say it');

    stillSignedIn(tester);
    expect(find.byType(SignInPanel), findsNothing);
    await tester.tap(find.widgetWithText(FilledButton, 'Sign in again'));
    await until(tester, () => shows(_dialogTitle), 'the sign-in question');
  });

  testWidgets('a refusal after a fresh sign-in is said again, without a loop', (
    tester,
  ) async {
    await open(tester);
    await openAlbum(tester);
    server.refuses = (url) => url.path.endsWith('/thumbnail/preview');
    await openItem(tester, _photo);
    await until(tester, () => shows(_dialogTitle), 'the sign-in question');
    final before = session(tester);
    await tester.tap(find.widgetWithText(FilledButton, 'Sign in'));
    await until(
      tester,
      () => !shows(_dialogTitle) && !identical(session(tester), before),
      'the new sign-in',
    );
    await elapse(tester);
    expect(find.byType(SignInPanel), findsNothing);
    expect(_Server.browser0.opened, hasLength(1));
    expect(find.text(_albumSays, skipOffstage: false), findsNothing);

    await openAlbum(tester);
    expect(find.text(_albumSays), findsNothing);
    await openItem(tester, _photo);
    await until(tester, () => shows(_dialogTitle), 'the question once more');
    await cancelSignIn(tester);
    expect(find.text(_albumSays), findsOneWidget);
    stillSignedIn(tester);
  });

  testWidgets(
    'without a sign-in callback, as in Hub, the failure is reported',
    (tester) async {
      phoneSized(tester);
      await real(tester, phone.seed);
      final adopted = await real(
        tester,
        () => phone
            .sessions(tokenClient: server.client)
            .adopt(serverAt(home), signedIn()),
      );
      final active = (adopted as SessionAdopted).session;
      final failed = <AccountSession>[];
      server.refuses = (url) => url.path.endsWith('/thumbnail/preview');
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          home: SignedInScreen(
            session: active,
            httpClient: server.client,
            isSessionActive: (_) => true,
            onAuthenticationFailure: (ended) async => failed.add(ended),
          ),
        ),
      );
      await settle(tester);
      await elapse(tester);
      await until(tester, () => shows('Summer'), 'the album list');
      await tester.tap(find.text('Summer'));
      await until(
        tester,
        () => find.byType(StubeMediaGrid).evaluate().isNotEmpty,
        'the album',
      );
      await elapse(tester);
      await openItem(tester, _photo);
      await until(tester, () => failed.isNotEmpty, 'the report');

      expect(find.text(_albumSays), findsNothing);
    },
  );
}
