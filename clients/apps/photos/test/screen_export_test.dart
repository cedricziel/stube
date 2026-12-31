// Opt-in host captures of the production Photos app. See test/README.md.
import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/app_root.dart';
import 'package:photos/backup/account_scope.dart';
import 'package:photos/backup/backup_start.dart';
import 'package:photos/backup/item_picture.dart';
import 'package:photos/backup/library_source.dart'
    show LibraryAccess, LibraryAlbum;
import 'package:photos/backup/restore_check.dart';
import 'package:photos/photos_backup_onboarding.dart';
import 'package:photos/photos_backup_status.dart';
import 'package:photos/photos_backup_status_screen.dart';
import 'package:photos/signed_in_screen.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/src/album_cover_header.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/album_session.dart';
import 'support/app_fixture.dart';
import 'support/bundled_font.dart';
import 'support/edit_album.dart';
import 'support/library_capture_fixture.dart';
import 'support/onboarding_ports.dart';
import 'support/search_capture_fixture.dart';
import 'support/search_session.dart';
import 'support/send_copy_fixture.dart';

final _screens = {
  'welcome',
  'find-your-stube',
  'found-server',
  'invitation',
  'invited-sign-in',
  'connected-sign-in',
  'albums',
  'album-contents',
  'album-selection',
  'album-share-several',
  'album-still-preview',
  'albums-empty',
  'shared-albums',
  'shared-album',
  'shared-album-photo',
  'album-share',
  'album-new',
  'album-edit',
  'album-save',
  'albums-tab',
  'albums-tab-loading',
  'albums-tab-sign-in',
  'albums-tab-left-behind',
  'albums-tab-left-behind-page',
  'albums-tab-left-behind-delete',
  'photo-access',
  'photo-access-off',
  'backup-setup',
  'backup-restored',
  'backup-idle',
  'backup-running',
  'backup-paused',
  'backup-failed',
  'backup-confirming',
  'backup-storage-full',
  'backup-household-full',
  'backup-too-large',
  for (final capture in LibraryCapture.values) capture.screen,
  for (final capture in SearchCapture.all) capture.screen,
};
const _forcePreviewUnavailable = bool.fromEnvironment(
  'PHOTOS_PREVIEW_EXPORT_FAIL',
);
const _dark = bool.fromEnvironment('PHOTOS_SCREEN_DARK');

/// The German screen, for the invitation, photo access, setup and a backup at rest.
const _german = bool.fromEnvironment('PHOTOS_SCREEN_GERMAN');
const _language = _german ? StubeLanguage.german : StubeLanguage.english;
const _drawTiles = bool.fromEnvironment('PHOTOS_SCREEN_TILES');

/// Another window for the album screens, as width x height, and its text size.
const _window = String.fromEnvironment('PHOTOS_SCREEN_SIZE');
final _size = switch (_window.split('x')) {
  [final width, final height] => Size(
    double.parse(width),
    double.parse(height),
  ),
  _ => const Size(393, 852),
};
final _textScale = double.parse(
  const String.fromEnvironment('PHOTOS_SCREEN_TEXT', defaultValue: '1'),
);
const _pixelRatio = 3.0;

/// How wide [_thumbnail] draws a grid picture; a preview is larger.
const _thumbnailWidth = 64;
const _syntheticThumbnailColors = {
  '00000000-0000-7000-8000-000000000001': 0xffb5122f,
  '00000000-0000-7000-8000-000000000002': 0xff99c62c,
  '00000000-0000-7000-8000-000000000003': 0xffb32bd0,
};

void main() {
  final output = Platform.environment['PHOTOS_SCREEN_EXPORT_DIR'];
  const screen = String.fromEnvironment('PHOTOS_SCREEN');
  late Phone phone;
  late Directory locks;

  setUp(() async {
    phone = await Phone.create();
    locks = await Directory.systemTemp.createTemp('photos-screen-locks');
    await loadBundledFont();
    final flutterRoot = Platform.environment['FLUTTER_ROOT'];
    if (flutterRoot == null) {
      fail('Run this exporter through flutter so FLUTTER_ROOT is set.');
    }
    final icons = await File(
      '$flutterRoot/bin/cache/artifacts/material_fonts/MaterialIcons-Regular.otf',
    ).readAsBytes();
    await (FontLoader(
      'MaterialIcons',
    )..addFont(Future.value(ByteData.sublistView(icons)))).load();
  });
  tearDown(() async {
    await phone.dispose();
    await locks.delete(recursive: true);
  });

  testWidgets('exports a settled production Photos screen', (tester) async {
    expect(_screens, contains(screen));
    if (screen == 'backup-restored') {
      tester.view.physicalSize = _size * _pixelRatio;
      tester.view.devicePixelRatio = _pixelRatio;
      addTearDown(tester.view.reset);
      await tester.pumpWidget(
        RepaintBoundary(
          key: const ValueKey('photos-screen-capture'),
          child: _restoredBackup(),
        ),
      );
      await tester.pump();
      await _export(tester, screen, _size, output!);
      return;
    }
    if (screen.startsWith('photo-access') || screen == 'backup-setup') {
      final off = screen == 'photo-access-off';
      final ports = FakePorts();
      if (screen == 'backup-setup') {
        ports.automaticPhone = 'phone';
        ports.albums = const [
          LibraryAlbum(id: 'camera', name: 'Camera', count: 1284),
        ];
      }
      tester.view.physicalSize = _size * _pixelRatio;
      tester.view.devicePixelRatio = _pixelRatio;
      addTearDown(tester.view.reset);
      tester.platformDispatcher.textScaleFactorTestValue = _textScale;
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      await tester.pumpWidget(
        RepaintBoundary(
          key: const ValueKey('photos-screen-capture'),
          child: MaterialApp(
            debugShowCheckedModeBanner: false,
            theme: _dark ? StubeTheme.dark() : StubeTheme.light(),
            builder: (context, child) =>
                StubeLanguageScope(language: _language, child: child!),
            home: StubeTranslated(
              child: Scaffold(
                body: PhotosBackupOnboarding(
                  scope: const AccountScope(
                    server: 'https://home.example.org',
                    account: 'alex',
                  ),
                  ports: ports.ports,
                  onFinished: (_) {},
                ),
              ),
            ),
          ),
        ),
      );
      ports.reads.single.complete(access(LibraryAccess.notDetermined));
      await tester.pumpAndSettle();
      final allow = _german ? 'Zugriff erlauben' : 'Allow access';
      final settings = _german ? 'Einstellungen öffnen' : 'Open settings';
      if (off) {
        await tester.tap(find.text(allow));
        await tester.pump();
        ports.requests.single.complete(access(LibraryAccess.denied));
        await tester.pumpAndSettle();
      }
      if (screen == 'backup-setup') {
        await tester.tap(find.text(allow));
        await tester.pump();
        ports.requests.single.complete(access(LibraryAccess.full));
        await tester.pump();
        ports.countReplies.single.complete(1284);
        await tester.pumpAndSettle();
      } else {
        expect(find.text(off ? settings : allow), findsOneWidget);
      }
      await _export(tester, screen, _size, output!);
      return;
    }
    if (screen.startsWith('backup-') && !screen.contains('restore')) {
      tester.view.physicalSize = _size * _pixelRatio;
      tester.view.devicePixelRatio = _pixelRatio;
      tester.platformDispatcher.textScaleFactorTestValue = _textScale;
      addTearDown(tester.view.reset);
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      // Drawn blocks of colour in place of the phone's pictures, or plain tiles.
      final pictures = _drawTiles
          ? (await tester.runAsync(_DrawnPictures.draw))!
          : null;
      await tester.pumpWidget(
        RepaintBoundary(
          key: const ValueKey('photos-screen-capture'),
          child: switch (screen) {
            'backup-idle' => _atRest(),
            'backup-running' || 'backup-paused' => _backup(
              paused: screen == 'backup-paused',
              pictures: pictures,
            ),
            _ => _backupLeft(screen),
          },
        ),
      );
      await tester.pump(const Duration(milliseconds: 300));
      if (pictures != null) {
        for (final bytes in pictures.drawn.values) {
          await tester.runAsync(
            () => precacheImage(
              MemoryImage(bytes),
              tester.element(find.byType(PhotosBackupStatusScreen)),
            ),
          );
        }
        await tester.pump();
      }
      await _export(tester, screen, _size, output!);
      return;
    }
    final searchCapture = SearchCapture.named(screen);
    if (searchCapture != null) {
      final app = (await tester.runAsync(SignedInSearch.create))!;
      addTearDown(() => tester.runAsync(app.dispose));
      final scene = SearchCaptureScene(app, searchCapture);
      await scene.show(
        tester,
        pixelRatio: _pixelRatio,
        wrap: (app) => RepaintBoundary(
          key: const ValueKey('photos-screen-capture'),
          child: app,
        ),
      );
      scene.expectState(tester);
      await _export(
        tester,
        screen,
        searchCapture.size,
        output!,
        // The foreground return is captured while Search checks, with its spinner showing.
        loading: searchCapture.state == SearchCaptureState.foregroundReturn,
      );
      await scene.release(tester);
      return;
    }
    final libraryCapture = LibraryCapture.named(screen);
    final library = libraryCapture == null
        ? null
        : LibraryCaptureFixture(libraryCapture);
    final size = libraryCapture?.size ?? _size;
    tester.view.physicalSize = size * _pixelRatio;
    tester.view.devicePixelRatio = _pixelRatio;
    tester.platformDispatcher.textScaleFactorTestValue = _textScale;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);

    final held = Completer<void>();
    final client = MockClient((request) async {
      if (screen == 'albums-tab-loading') await held.future;
      if (screen == 'albums-tab-sign-in') return http.Response('{}', 401);
      if (request.url.path == '/.well-known/stube') {
        return http.Response(
          jsonEncode({
            'name': 'stube',
            'version': '0.1.0',
            'modules': const <Object?>[],
            'links': {
              'openid-configuration': '$home/.well-known/openid-configuration',
            },
          }),
          200,
          headers: {'content-type': 'application/json'},
        );
      }
      if (request.url.path == '/.well-known/openid-configuration') {
        return http.Response(
          jsonEncode({
            'issuer': home,
            'authorization_endpoint': '$home/oauth/authorize',
            'token_endpoint': '$home/oauth/token',
            'jwks_uri': '$home/.well-known/jwks.json',
          }),
          200,
          headers: {'content-type': 'application/json'},
        );
      }
      if (request.url.path == '/api/v1/household/members') {
        return _json([
          {
            'id': _sam,
            'username': 'sam',
            'display_name': 'Sam',
            'email': null,
            'role': 'member',
          },
          if (screen == 'album-share')
            {
              'id': _robin,
              'username': 'robin',
              'display_name': 'Robin',
              'email': null,
              'role': 'member',
            },
        ]);
      }
      if (screen.startsWith('albums-tab-left-behind') &&
          request.url.path == '/api/photos/v1/albums/left-behind') {
        return _json([
          for (final (id, title, people) in const [
            ('55555555-5555-7555-8555-555555555555', 'Summer by the lake', 2),
            ('66666666-6666-7666-8666-666666666666', 'Birthday', null),
          ])
            {
              'id': 'stube:photos:album:$id',
              'title': title,
              'left_by': _sam,
              'everyone_in_household': people == null,
              'people': people,
            },
        ]);
      }
      if (request.url.path == '/api/v1/household/former-members') {
        return _json([
          {'id': _sam, 'display_name': 'Sam'},
        ]);
      }
      if (request.url.path == '/api/v1/shares') {
        return _json([_shareWithSam]);
      }
      if (request.url.queryParameters['filter'] == 'shared') {
        // With nothing shared the account page stays on the empty own albums.
        if (screen == 'albums-empty') return _json([]);
        return _json([
          for (final (id, title) in const [
            ('33333333-3333-7333-8333-333333333333', 'Summer by the lake'),
            ('44444444-4444-7444-8444-444444444444', 'Birthday'),
          ])
            {
              ..._album(id, title),
              'description': '',
              'role': 'viewer',
              'shared': true,
              'owner': _sam,
            },
        ]);
      }
      if (request.url.path == '/api/photos/v1/albums') {
        return _json(
          screen == 'albums-empty'
              ? []
              : [
                  {..._album(_family, 'Family'), 'shared': true},
                  _album('22222222-2222-7222-8222-222222222222', 'Garden'),
                ],
        );
      }
      if (request.url.path.endsWith('/albums/$_family')) {
        return http.Response(
          jsonEncode({
            ..._album(_family, 'Family'),
            'id': 'stube:photos:album:$_family',
            'revision': 1,
            'sort': 'taken_desc',
            'created_at': '2026-01-01T00:00:00Z',
            'not_shown_to_others': 1,
            if (screen == 'album-share')
              'audience': {'everyone': false, 'accounts': <String>[]},
          }),
          200,
          headers: {'content-type': 'application/json'},
        );
      }
      if (request.url.path.endsWith('/assets')) {
        return _json([
          _asset('00000000-0000-7000-8000-000000000001'),
          _asset('00000000-0000-7000-8000-000000000002'),
          _asset('00000000-0000-7000-8000-000000000003'),
        ]);
      }
      if (_forcePreviewUnavailable &&
          request.url.path.endsWith('/thumbnail/preview')) {
        return http.Response('', 404);
      }
      if (request.url.path.contains('/thumbnail/')) {
        return http.Response.bytes(await _thumbnail(request.url.path), 200);
      }
      return http.Response('', 404);
    });
    AccountSession? activeSession;

    if (screen == 'connected-sign-in') {
      await real(tester, () async {
        await phone.seed();
        phone.secrets.values.clear();
      });
    } else if (library != null) {
      await real(tester, phone.seed);
    } else if (screen == 'albums-tab-sign-in') {
      activeSession = await albumSession(
        tester,
        accountId: subject,
        locks: locks,
        revoked: true,
      );
    } else if (screen == 'albums' ||
        screen.startsWith('albums-tab') ||
        screen == 'album-contents' ||
        screen == 'album-selection' ||
        screen == 'album-share-several' ||
        screen == 'album-new' ||
        screen == 'album-edit' ||
        screen == 'album-still-preview' ||
        screen == 'album-save' ||
        screen == 'albums-empty' ||
        screen.startsWith('shared-album')) {
      activeSession = await _session(tester, locks);
    } else if (screen == 'album-share') {
      activeSession = await albumSession(
        tester,
        accountId: subject,
        locks: locks,
        household: _household,
      );
    }

    await library?.prepare(tester);
    await tester.pumpWidget(
      RepaintBoundary(
        key: const ValueKey('photos-screen-capture'),
        child: library != null
            ? library.app(phone)
            : activeSession == null
            ? MaterialApp(
                debugShowCheckedModeBanner: false,
                theme: StubeTheme.light(),
                darkTheme: StubeTheme.dark(),
                themeMode: _dark ? ThemeMode.dark : ThemeMode.light,
                builder: (context, child) =>
                    StubeLanguageScope(language: _language, child: child!),
                home: AppRoot(
                  httpClient: client,
                  openStorage: phone.open,
                  secrets: phone.secrets,
                  browser: _NoBrowser(),
                  openInBrowser: (_) async => true,
                  lockTimeout: const Duration(milliseconds: 200),
                ),
              )
            : MaterialApp(
                debugShowCheckedModeBanner: false,
                theme: _dark ? StubeTheme.dark() : StubeTheme.light(),
                home: SignedInScreen(
                  session: activeSession,
                  httpClient: client,
                  copies:
                      screen == 'album-save' ||
                          screen == 'album-still-preview' ||
                          screen == 'album-selection' ||
                          screen == 'album-share-several' ||
                          screen == 'shared-album-photo'
                      ? PhotosSendCopyService(
                          sharer: FakeSharer(),
                          saver: FakeSaver(),
                          tempRoot: () async => locks,
                          sweepsShareCache: false,
                        )
                      : null,
                  isSessionActive: (_) => true,
                  onAuthenticationFailure: (_) async {},
                  onReauthenticate: (_) {},
                  libraryContentBuilder: _onTab(screen)
                      ? (_) => const SizedBox.shrink()
                      : null,
                  onSignOut: (_) async {},
                ),
              ),
      ),
    );
    await (library?.settleScreen(tester) ?? settle(tester));
    if (_onTab(screen) && !screen.startsWith('albums-tab')) {
      await tester.tap(find.text('Albums'));
      await tester.pump();
      await settle(tester);
    }

    switch (screen) {
      case 'library':
        expect(find.byType(StubeMediaTile), findsWidgets);
        expect(find.text('July 2026'), findsOneWidget);
        break;
      case 'library-320-short':
        expect(find.byType(StubeMediaTile), findsWidgets);
        break;
      case 'still-viewer':
      case 'still-viewer-320-short':
      case 'still-viewer-wide':
        expect(find.text('Photo 3 of 7'), findsOneWidget);
        expect(find.byTooltip('Reset zoom'), findsNothing);
        break;
      case 'library-empty':
        expect(find.text('No photos yet'), findsOneWidget);
        break;
      case 'library-error':
        expect(find.widgetWithText(FilledButton, 'Retry'), findsOneWidget);
        break;
      case 'welcome':
        expect(find.text('Stube Photos'), findsOneWidget);
        break;
      case 'find-your-stube':
        await passWelcome(tester);
        expect(find.text('Find your Stube'), findsOneWidget);
        break;
      case 'invitation':
      case 'invited-sign-in':
        await tester.tap(
          find.text(
            _german
                ? 'Ich habe einen Einladungslink'
                : 'I have an invitation link',
          ),
        );
        await tester.pumpAndSettle();
        expect(
          find.text(_german ? 'Einladung verwenden' : 'Use your invitation'),
          findsOneWidget,
        );
        if (screen == 'invited-sign-in') {
          await tester.enterText(find.byType(TextField), '$home/invite/sample');
          await tester.pump();
          await tester.tap(
            find.widgetWithText(FilledButton, 'Open invitation'),
          );
          await settle(
            tester,
            done: () => find.text('Found').evaluate().isNotEmpty,
          );
        }
        break;
      case 'found-server':
        await passWelcome(tester);
        await tester.enterText(find.byType(TextField), home);
        await tester.pump();
        await tester.tap(find.widgetWithText(FilledButton, 'Connect'));
        await settle(
          tester,
          done: () => find.text('Found').evaluate().isNotEmpty,
        );
        break;
      case 'connected-sign-in':
        expect(
          find.text('Sign in to ${shownAddress(Uri.parse(home))}'),
          findsOneWidget,
        );
        expect(find.widgetWithText(FilledButton, 'Sign in'), findsOneWidget);
        break;
      case 'albums-tab':
      case 'albums-tab-loading':
      case 'albums-tab-sign-in':
      case 'albums-tab-left-behind':
      case 'albums-tab-left-behind-page':
      case 'albums-tab-left-behind-delete':
        tester
            .widget<NavigationBar>(find.byType(NavigationBar))
            .onDestinationSelected!
            .call(1);
        await tester.pump();
        if (screen == 'albums-tab-loading') {
          await tester.pump(const Duration(seconds: 1));
          expect(find.text('Loading albums'), findsOneWidget);
        } else {
          await settle(tester);
          await tester.pump(const Duration(seconds: 1));
          expect(
            find.text(
              screen == 'albums-tab-sign-in' ? 'Sign in again' : 'Family',
            ),
            findsOneWidget,
          );
          final entry = find.widgetWithText(ListTile, 'Albums left behind (2)');
          if (screen.startsWith('albums-tab-left-behind')) {
            await settle(tester, done: () => entry.evaluate().isNotEmpty);
            expect(entry, findsOneWidget);
          }
          if (screen.endsWith('-page') || screen.endsWith('-delete')) {
            tester.widget<ListTile>(entry).onTap!.call();
            await tester.pump();
            await tester.pump(const Duration(seconds: 1));
            expect(find.text('Summer by the lake'), findsOneWidget);
          }
          if (screen.endsWith('-delete')) {
            tester
                .widget<TextButton>(
                  find.widgetWithText(TextButton, 'Delete').first,
                )
                .onPressed!
                .call();
            await tester.pump();
            await tester.pump(const Duration(seconds: 1));
            expect(find.text('Delete album'), findsOneWidget);
          }
        }
        break;
      case 'albums':
      case 'albums-empty':
        await tester.pump();
        await settle(tester);
        if (screen == 'albums-empty') {
          expect(find.text('No albums yet'), findsOneWidget);
          expect(find.text('Albums you own will appear here.'), findsOneWidget);
          expect(find.text('Not available yet'), findsOneWidget);
        } else {
          expect(find.text('Signed in as Alex'), findsOneWidget);
          expect(find.text('Family'), findsOneWidget);
          expect(find.text('Garden'), findsOneWidget);
        }
        break;
      case 'shared-albums':
      case 'shared-album':
      case 'shared-album-photo':
        await tester.pump();
        await settle(tester);
        await tester.tap(find.text('Shared with me'));
        await tester.pump();
        await settle(tester);
        expect(find.text('Shared by Sam · 3 items'), findsNWidgets(2));
        if (screen.startsWith('shared-album') && screen != 'shared-albums') {
          tester
              .widget<ListTile>(
                find.widgetWithText(ListTile, 'Summer by the lake'),
              )
              .onTap!
              .call();
          await tester.pump();
          await settle(
            tester,
            done: () => find.byType(RawImage).evaluate().length >= 3,
          );
          expect(find.text('Shared by Sam · 3 items'), findsOneWidget);
        }
        if (screen == 'shared-album-photo') {
          await _openFirstPhoto(tester);
          expect(find.byTooltip('Save to phone'), findsOneWidget);
          expect(find.byTooltip('Photo info'), findsNothing);
          expect(find.byTooltip('More actions'), findsNothing);
        }
        break;
      case 'album-new':
      case 'album-edit':
        await tester.pump();
        if (screen == 'album-new') {
          final named = find.text('New album');
          await tester.tap(
            named.evaluate().isEmpty ? find.byTooltip('New album') : named,
          );
          await tester.pump();
          await settle(tester);
        } else {
          await openAlbumEditor(tester, 'Family', () async {
            await tester.pump();
            await settle(tester);
          });
        }
        expect(find.byType(StubePageBar), findsOneWidget);
        break;
      case 'album-share':
      case 'album-contents':
      case 'album-selection':
      case 'album-share-several':
      case 'album-still-preview':
      case 'album-save':
        await tester.pump();
        await settle(tester);
        tester
            .widget<InkWell>(
              find
                  .ancestor(
                    of: find.text('Family'),
                    matching: find.byType(InkWell),
                  )
                  .first,
            )
            .onTap!
            .call();
        await tester.pump();
        await settle(tester);
        expect(find.text('Family'), findsOneWidget);
        expect(find.byType(StubeMediaGrid), findsOneWidget);
        await settle(
          tester,
          done: () =>
              find
                  .byType(RawImage)
                  .evaluate()
                  .map((element) => (element.widget as RawImage).image)
                  .whereType<ui.Image>()
                  .length >=
              3,
        );
        final thumbnails = find
            .byType(RawImage)
            .evaluate()
            .map((element) => (element.widget as RawImage).image)
            .whereType<ui.Image>();
        expect(
          thumbnails,
          hasLength(greaterThanOrEqualTo(3)),
          reason: 'synthetic thumbnails are decoded, one also on the cover',
        );
        // The grid's thumbnails alone make three, so the cover is waited for by itself,
        // and until its preview has taken the place of the thumbnail.
        // Large text on a small phone leaves the header without a cover.
        final arch = find.descendant(
          of: find.byType(AlbumCoverHeader),
          matching: find.byType(PhotosAlbumCover),
        );
        if (arch.evaluate().isNotEmpty) {
          bool covered() => tester
              .widgetList<RawImage>(
                find.descendant(of: arch, matching: find.byType(RawImage)),
              )
              .map((picture) => picture.image?.width ?? 0)
              .any(
                (width) => _forcePreviewUnavailable
                    ? width > 0
                    : width > _thumbnailWidth,
              );
          await settle(tester, done: covered);
          expect(covered(), isTrue, reason: 'the cover is decoded');
        }
        if (screen == 'album-share') {
          tester
              .widget<IconButton>(
                find.ancestor(
                  of: find.byIcon(Icons.person_add_alt_outlined),
                  matching: find.byType(IconButton),
                ),
              )
              .onPressed!
              .call();
          await tester.pump();
          await settle(tester);
          expect(find.text('Who can see it'), findsOneWidget);
          expect(find.text('Sam'), findsOneWidget);
          expect(find.text('Robin'), findsOneWidget);
          expect(find.textContaining('Can view'), findsWidgets);
        }
        if (screen == 'album-selection' || screen == 'album-share-several') {
          // Called directly: the capture has no asset for the tap ripple.
          tester
              .widget<AlbumCoverHeader>(find.byType(AlbumCoverHeader))
              .menu
              .singleWhere((action) => action.label == 'Select photos')
              .onPressed!
              .call();
          await settle(tester);
          final grid = tester.widget<StubeMediaGrid>(
            find.byType(StubeMediaGrid),
          );
          for (final item in grid.sections.single.items.take(2)) {
            grid.onTap!(item);
          }
          await settle(tester);
          expect(find.text('2 selected'), findsOneWidget);
        }
        if (screen == 'album-share-several') {
          tester
              .widget<TextButton>(find.widgetWithText(TextButton, 'Share'))
              .onPressed!
              .call();
          await settle(tester);
          // The sheet slides up over the album.
          await tester.pump(const Duration(seconds: 1));
          expect(
            find.text('Choose where to send').hitTestable(),
            findsOneWidget,
          );
        }
        if (screen == 'album-still-preview' || screen == 'album-save') {
          await _openFirstPhoto(tester);
          expect(find.byTooltip('More actions'), findsOneWidget);
        }
        if (screen == 'album-save') {
          await tester.tap(find.byTooltip('Save to phone'));
          await tester.pump();
          await settle(tester);
          expect(
            find.byKey(const ValueKey('photos-send-copy-confirm')),
            findsOneWidget,
          );
        }
        break;
    }

    await _export(
      tester,
      screen,
      size,
      output!,
      loading: screen == 'albums-tab-loading',
    );
  }, skip: output == null);
}

/// The Backup screen of a phone whose server was restored from an older backup.
Widget _restoredBackup() => MaterialApp(
  debugShowCheckedModeBanner: false,
  theme: _dark ? StubeTheme.dark() : StubeTheme.light(),
  home: PhotosBackupStatusScreen(
    status: ValueNotifier(
      PhotosBackupStatus(
        phase: PhotosBackupPhase.idle,
        waitingCount: 2,
        waiting: [
          for (final (i, name) in ['IMG_2041.HEIC', 'IMG_2042.HEIC'].indexed)
            PhotosBackupWaitingItem(
              id: 'w$i',
              name: name,
              hold: PhotosBackupHold.waitingForWifi,
            ),
        ],
      ),
    ),
    onRetryFailed: () {},
    now: () => DateTime(2026, 6, 12, 9),
    start: const BackupStartsAllTime(),
    restore: RestoreNotice(
      status: const RestoreStatus(
        pending: false,
        restored: true,
        resent: 2,
        notOnPhone: 1,
        notCovered: 0,
        report: true,
      ),
      onDismiss: () {},
    ),
  ),
);

/// The Backup screen while a run goes, or held part-way through one.
final class _DrawnPictures extends BackupItemPictures {
  _DrawnPictures(this.drawn);

  final Map<String, Uint8List> drawn;

  static Future<_DrawnPictures> draw() async {
    const colors = {
      'now': 0xff1f6f64,
      'b': 0xff8a5a00,
      'c': 0xff5b4b8a,
      'd': 0xff8a2f4b,
      'x': 0xff2f5d8a,
      'y': 0xff4f7a28,
      'z': 0xff7a4a28,
    };
    final drawn = <String, Uint8List>{};
    for (final MapEntry(:key, :value) in colors.entries) {
      final recorder = ui.PictureRecorder();
      Canvas(recorder)
        ..drawColor(Color(value), BlendMode.src)
        ..drawCircle(
          const Offset(130, 70),
          45,
          Paint()..color = const Color(0x66ffffff),
        );
      final image = await recorder.endRecording().toImage(200, 200);
      final data = await image.toByteData(format: ui.ImageByteFormat.png);
      drawn[key] = data!.buffer.asUint8List();
    }
    return _DrawnPictures(drawn);
  }

  @override
  Future<Uint8List?> thumbnail(String localId) async => drawn[localId];

  @override
  Future<String?> name(String localId) async => null;
}

Widget _atRest() => MaterialApp(
  debugShowCheckedModeBanner: false,
  theme: _dark ? StubeTheme.dark() : StubeTheme.light(),
  builder: (context, child) =>
      StubeLanguageScope(language: _language, child: child!),
  home: PhotosBackupStatusScreen(
    status: ValueNotifier(
      PhotosBackupStatus(
        phase: PhotosBackupPhase.idle,
        lastRun: DateTime(2026, 6, 12, 8, 56),
      ),
    ),
    onRetryFailed: () {},
    now: () => DateTime(2026, 6, 12, 9),
    start: const BackupStartsAllTime(),
    notRecorded: 0,
    range: const PhotosBackupRange(),
  ),
);

Widget _backup({required bool paused, BackupItemPictures? pictures}) =>
    MaterialApp(
      debugShowCheckedModeBanner: false,
      theme: _dark ? StubeTheme.dark() : StubeTheme.light(),
      home: PhotosBackupStatusScreen(
        status: ValueNotifier(
          PhotosBackupStatus(
            phase: paused
                ? PhotosBackupPhase.waiting
                : PhotosBackupPhase.backingUp,
            hold: paused ? PhotosBackupHold.waitingForWifi : null,
            progress: paused
                ? null
                : PhotosBackupProgress(
                    doneItems: 286,
                    totalItems: 1327,
                    currentName: 'IMG_2041.HEIC',
                    currentBytesSent: 2000000,
                    currentBytesTotal: 3400000,
                    currentId: 'now',
                    nextIds: const ['b', 'c', 'd'],
                    savedIds: const ['x', 'y', 'z'],
                    startedAt: DateTime(2026, 6, 12, 17, 45),
                  ),
            savedCount: paused ? 412 : null,
            heldSince: paused ? DateTime(2026, 6, 12, 8, 58) : null,
            waitingCount: paused ? 915 : 0,
            waiting: [
              if (paused)
                for (final (id, name) in [
                  ('now', 'IMG_2041.HEIC'),
                  ('b', 'IMG_2042.HEIC'),
                ])
                  PhotosBackupWaitingItem(
                    id: id,
                    name: name,
                    hold: PhotosBackupHold.waitingForWifi,
                  ),
            ],
            lastRun: DateTime(2026, 6, 12, 8, 56),
          ),
        ),
        pictures: pictures,
        onRetryFailed: () {},
        onUseMobileData: paused ? (_, _) {} : null,
        notRecorded: 0,
        now: () => DateTime(2026, 6, 12, 9),
        destination: paused ? null : 'On Wi-Fi',
      ),
    );

final _queuedRows = [
  for (final day in ['10', '11'])
    PhotosBackupWaitingItem(
      id: day,
      name: 'Photo, $day Jun 2026',
      hold: PhotosBackupHold.notStarted,
    ),
];

Widget _backupLeft(String screen) => MaterialApp(
  debugShowCheckedModeBanner: false,
  theme: _dark ? StubeTheme.dark() : StubeTheme.light(),
  home: PhotosBackupStatusScreen(
    status: ValueNotifier(switch (screen) {
      'backup-failed' => PhotosBackupStatus(
        phase: PhotosBackupPhase.idle,
        failed: const [
          PhotosBackupFailedItem(
            id: 'a',
            name: 'Video, 8 Jun 2026',
            reason: 'Your phone couldn’t read this video. Check that it opens on your phone, then retry.',
          ),
          PhotosBackupFailedItem(
            id: 'b',
            name: 'Photo, 9 Jun 2026',
            reason: 'Stube couldn’t finish saving this photo.',
          ),
        ],
        waitingCount: 1,
        tooLargeCount: 1,
        tooLarge: const [
          PhotosBackupWaitingItem(
            id: 'c',
            name: 'Video, 10 Jun 2026',
            hold: PhotosBackupHold.tooLarge,
          ),
        ],
        lastRun: DateTime(2026, 6, 12, 8, 56),
      ),
      'backup-confirming' => PhotosBackupStatus(
        phase: PhotosBackupPhase.idle,
        sentCount: 12,
        waitingCount: 12,
        waiting: _queuedRows,
        lastRun: DateTime(2026, 6, 12, 8, 56),
      ),
      'backup-too-large' => PhotosBackupStatus(
        phase: PhotosBackupPhase.idle,
        waitingCount: 1,
        tooLargeCount: 1,
        tooLarge: const [
          PhotosBackupWaitingItem(
            id: 'c',
            name: 'Video, 10 Jun 2026',
            hold: PhotosBackupHold.tooLarge,
          ),
        ],
        lastRun: DateTime(2026, 6, 12, 8, 56),
      ),
      _ => PhotosBackupStatus(
        phase: PhotosBackupPhase.paused,
        hold: screen == 'backup-household-full'
            ? PhotosBackupHold.storageFullHousehold
            : PhotosBackupHold.storageFullAccount,
        retryNotBefore: DateTime(2026, 6, 12, 15),
        waitingCount: 7,
        waiting: _queuedRows,
        lastRun: DateTime(2026, 6, 12, 8, 56),
      ),
    }),
    onRetryFailed: () {},
    now: () => DateTime(2026, 6, 12, 9),
  ),
);

/// The screens of an open album are captured on the Albums tab, where people see them.
bool _onTab(String screen) => const [
  'albums-tab',
  'album-contents',
  'album-selection',
  'album-new',
  'album-edit',
  'album-still-preview',
  'album-save',
  'shared-album',
  'album-share',
].any(screen.startsWith);

/// Writes the settled capture boundary of [screen] as a PNG into [output].
Future<void> _export(
  WidgetTester tester,
  String screen,
  Size size,
  String output, {
  bool loading = false,
}) async {
  if (!loading) expect(find.byType(StubeLoading), findsNothing);
  expect(tester.takeException(), isNull);
  expect(
    tester.getSize(find.byKey(const ValueKey('photos-screen-capture'))),
    size,
  );

  final directory = Directory(output);
  await tester.runAsync(() => directory.create(recursive: true));
  final boundary = tester.renderObject<RenderRepaintBoundary>(
    find.byKey(const ValueKey('photos-screen-capture')),
  );
  final image = await boundary.toImage(pixelRatio: _pixelRatio);
  final data = await tester.runAsync(
    () => image.toByteData(format: ui.ImageByteFormat.png),
  );
  final bytes = data!.buffer.asUint8List();
  final codec = (await tester.runAsync(() => ui.instantiateImageCodec(bytes)))!;
  final frame = (await tester.runAsync(() => codec.getNextFrame()))!;
  expect(frame.image.width, (size.width * _pixelRatio).round());
  expect(frame.image.height, (size.height * _pixelRatio).round());
  await tester.runAsync(
    () => File('${directory.path}/$screen.png').writeAsBytes(bytes),
  );
  frame.image.dispose();
  codec.dispose();
  image.dispose();
}

/// Opens the first photo of the open album and waits for its picture and the page turn.
Future<void> _openFirstPhoto(WidgetTester tester) async {
  final grid = tester.widget<StubeMediaGrid>(find.byType(StubeMediaGrid));
  grid.onOpen!(grid.sections.first.items.first);
  await tester.pump();
  expect(
    await _waitForDecodedPreviewImage(tester),
    isNotNull,
    reason: 'the photo must decode before export',
  );
  await tester.pump(const Duration(seconds: 1));
  expect(find.byTooltip('Back to album contents'), findsOneWidget);
}

Future<ui.Image?> _waitForDecodedPreviewImage(WidgetTester tester) async {
  final preview = find.byKey(const ValueKey('photos-library-still-image'));
  final rawImages = find.descendant(
    of: preview,
    matching: find.byType(RawImage),
  );
  for (var attempt = 0; attempt < 80; attempt++) {
    for (final element in rawImages.evaluate()) {
      final image = (element.widget as RawImage).image;
      if (image != null) return image;
    }
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 25)),
    );
    await tester.pump(const Duration(milliseconds: 50));
  }
  return null;
}

class _NoBrowser implements BrowserAuthenticator {
  @override
  Future<Uri?> authenticate(Uri authorizationUrl) async => null;
}

http.Response _json(List<Map<String, Object?>> items) => http.Response(
  jsonEncode({'items': items, 'next_cursor': null}),
  200,
  headers: {'content-type': 'application/json'},
);

Future<AccountSession> _session(WidgetTester tester, Directory locks) async {
  final server = serverAt(home);
  final tokens = TokenManager.forAccount(
    server: server.origin,
    accountId: subject,
    secrets: FakeSecrets(),
    httpClient: MockClient((_) async => http.Response('{}', 500)),
    tokenEndpoint: server.metadata!.tokenEndpoint,
    clientId: 'stube-app-photos',
    lockDirectory: locks,
  );
  await real(
    tester,
    () => tokens.adopt(
      TokenSet(
        accessToken: accessToken,
        refreshToken: refreshToken,
        expiresAt: DateTime.now().add(const Duration(hours: 1)),
        scopes: const ['photos:read'],
      ),
      SignedInAccount(subject: subject, sessionId: 'synthetic-session'),
      server: server.origin,
    ),
  );
  return AccountSession(
    record: AccountRecord(
      server: Uri.parse(home),
      accountId: subject,
      name: 'Alex',
    ),
    server: server,
    tokens: tokens,
  );
}

const _family = '11111111-1111-7111-8111-111111111111';
const _household = 'stube:core:household:00000000-0000-7000-8000-0000000000ff';
const _robin = 'stube:core:account:00000000-0000-7000-8000-00000000005b';
const _sam = 'stube:core:account:00000000-0000-7000-8000-00000000005a';

Map<String, Object?> _album(String id, String title) => {
  'count': 3,
  'description': 'Synthetic example album',
  'id': id,
  'role': 'owner',
  'shared': false,
  'title': title,
  'updated_at': '2026-01-01T00:00:00Z',
};

const _shareWithSam = {
  'id': 'stube:core:share:00000000-0000-7000-8000-00000000005c',
  'object': {
    'id': 'stube:photos:album:$_family',
    'type': 'photos/album',
    'title': 'Family',
    'icon': 'album',
    'updated_at': '2026-01-01T00:00:00Z',
    'deep_link': '/photos/albums/x',
  },
  'subject': _sam,
  'role': 'viewer',
  'created_at': '2026-01-01T00:00:00Z',
};

Map<String, Object?> _asset(String id) => {
  'archived': false,
  'favourite': false,
  'has_motion': false,
  'id': 'stube:photos:asset:$id',
  'kind': 'photo',
  'taken_local': '2026-01-01T00:00:00',
  'thumb_v': 'synthetic-v1',
  'thumbhash': 'AQID',
};

Future<Uint8List> _thumbnail(String seed) async {
  final recorder = ui.PictureRecorder();
  final canvas = ui.Canvas(recorder);
  final id = _syntheticThumbnailColors.keys.firstWhere(seed.contains);
  final large = seed.endsWith('/preview');
  if (large) {
    canvas
      ..scale(16)
      ..translate(8, 0);
  }
  canvas.drawColor(ui.Color(_syntheticThumbnailColors[id]!), ui.BlendMode.src);
  // The synthetic scene's light shapes take the theme's surface, not a literal colour.
  final paint = ui.Paint()..color = StubeTheme.light().colorScheme.surface;
  canvas.drawCircle(const ui.Offset(22, 24), 12, paint);
  canvas.drawRect(const ui.Rect.fromLTWH(34, 30, 22, 25), paint);
  final picture = recorder.endRecording();
  final image = await (large
      ? picture.toImage(1280, 960)
      : picture.toImage(_thumbnailWidth, _thumbnailWidth));
  final bytes = await image.toByteData(format: ui.ImageByteFormat.png);
  final result = bytes!.buffer.asUint8List();
  image.dispose();
  picture.dispose();
  return result;
}
