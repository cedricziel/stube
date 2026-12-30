import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/app_fixture.dart';
import 'support/send_copy_fixture.dart';
import 'support/server_preview.dart';

const _asset = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-000000000001';
const _url = 'https://home.example.org/s/#secret-token';
const _password = 'sesame-password';

class _Sharer implements PhotosLinkSharer {
  final sent = <String>[];
  bool dismiss = false;

  @override
  bool available = true;

  @override
  Future<bool> share(String url, {Rect? origin}) async {
    sent.add(url);
    return !dismiss;
  }
}

/// The share routes of a server.
class _Links {
  bool may = true;
  bool offline = false;
  bool loseCreateAnswer = false;
  bool refuse = false;
  final live = <String, bool>{};
  final bodies = <Map<String, Object?>>[];
  final keys = <String, String>{};

  Future<http.StreamedResponse> answer(http.BaseRequest request) async {
    final path = request.url.path;
    if (offline) throw http.ClientException('offline');
    if (path == '/api/v1/authz/check') return _json({'allowed': may});
    if (request.method == 'DELETE') {
      live.remove(path.split('/').last);
      return _json(null, 204);
    }
    if (request.method == 'POST') {
      if (refuse) {
        return http.StreamedResponse(
          Stream.value(
            utf8.encode(
              jsonEncode({
                'type': 'urn:stube:problem:validation-failed',
                'title': 'Refused',
                'status': 422,
              }),
            ),
          ),
          422,
          headers: {'content-type': 'application/problem+json'},
        );
      }
      final body =
          jsonDecode((request as http.Request).body) as Map<String, Object?>;
      // As the server does, a repeat under the same key makes no second link.
      final id = keys.putIfAbsent(request.headers['idempotency-key']!, () {
        bodies.add(body);
        return 'l${bodies.length}';
      });
      live[id] = body['password'] != null;
      if (loseCreateAnswer) throw http.ClientException('cut');
      return _json({
        'id': id,
        'object': _object,
        'role': 'viewer',
        'has_password': live[id],
        'expires_at': body['expires_at'],
        'token': 'secret-token',
        'url': _url,
      }, 201);
    }
    return _json({
      'items': [
        for (final MapEntry(:key, :value) in live.entries)
          {
            'id': key,
            'object': _object,
            'role': 'viewer',
            'has_password': value,
            'expires_at': '2030-01-02T10:00:00Z',
            'created_at': '2029-12-26T10:00:00Z',
          },
      ],
      'next_cursor': null,
    });
  }

  static const _object = {
    'id': _asset,
    'type': 'photos/asset',
    'title': 'Photo',
    'deep_link': '/photos/asset/1',
    'icon': 'photos',
    'updated_at': '2029-01-01T00:00:00Z',
  };

  static http.StreamedResponse _json(Object? body, [int status = 200]) =>
      http.StreamedResponse(
        Stream.value(body == null ? [] : utf8.encode(jsonEncode(body))),
        status,
        headers: {'content-type': 'application/json'},
      );
}

void main() {
  late _Links links;
  late _Sharer sharer;
  late List<String> copied;
  late List<String> logged;

  setUp(() {
    links = _Links();
    sharer = _Sharer();
    copied = [];
    logged = [];
  });

  Future<void> open(
    WidgetTester tester, {
    bool motion = false,
    bool copies = false,
    StubeLanguage language = StubeLanguage.english,
  }) async {
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      (call) async {
        if (call.method == 'Clipboard.setData') {
          copied.add((call.arguments as Map)['text'] as String);
        }
        return null;
      },
    );
    final print = debugPrint;
    debugPrint = (message, {wrapWidth}) => logged.add(message ?? '');
    addTearDown(() => debugPrint = print);
    final directory = await real(
      tester,
      () => Directory.systemTemp.createTemp('link'),
    );
    addTearDown(() => directory.deleteSync(recursive: true));
    final session = await real(tester, () => sendCopySession(directory));
    final transport = MockClient.streaming((request, _) async {
      if (request.url.path.startsWith('/api/v1/')) return links.answer(request);
      return http.StreamedResponse(Stream.value(serverPreview()), 200);
    });
    await tester.pumpWidget(
      StubeLanguageScope(
        language: language,
        chosen: language,
        child: MaterialApp(
          locale: language.locale,
          supportedLocales: const [Locale('en'), Locale('de')],
          localizationsDelegates: GlobalMaterialLocalizations.delegates,
          theme: StubeTheme.light(),
          restorationScopeId: 'app',
          home: PhotosLibraryStillPreview(
            session: session,
            item: PhotosTimelineBucketItem.fromJson({
              'archived': false,
              'favourite': false,
              'has_motion': motion,
              'id': _asset,
              'kind': 'photo',
              'taken_local': '2026-04-05T23:30:00',
              'thumb_v': 'v1',
            }),
            isSessionActive: (_) => true,
            isCurrent: () => true,
            ownershipChanges: ValueNotifier(0),
            createClient: ({required session, required isCurrent}) =>
                OwnerAlbumContentsClient(
                  session: session,
                  httpClient: transport,
                  isCurrent: isCurrent,
                  onAuthenticationFailure: (_) async {},
                  endSessionOnAuthenticationFailure: false,
                ),
            onAssetDenied: () {},
            onReauthenticationRequired: () {},
            retryDeadline: () => null,
            onRetryAfter: (_) {},
            linkSharer: sharer,
            sendCopy: copies
                ? PhotosSendCopyService(
                    sharer: FakeSharer(),
                    saver: FakeSaver(),
                    tempRoot: () async => directory,
                    sweepsShareCache: false,
                  )
                : null,
          ),
        ),
      ),
    );
    await settleOrFail(
      tester,
      done: () => find.byType(StubeLoading).evaluate().isEmpty,
      what: 'the preview',
    );
    await tester.pumpAndSettle();
  }

  Future<void> openSheet(WidgetTester tester) async {
    await tester.tap(find.byTooltip('Share link'));
    await tester.pumpAndSettle();
  }

  Future<void> tap(WidgetTester tester, String text) async {
    await tester.tap(find.text(text));
    await tester.pumpAndSettle();
  }

  testWidgets('no_link_action_without_the_share_permission', (tester) async {
    links.may = false;
    await open(tester);
    expect(find.byTooltip('Share link'), findsNothing);
  });

  testWidgets('a_link_is_made_then_sent_or_copied', (tester) async {
    await open(tester);
    await openSheet(tester);
    expect(
      find.text(
        'People with the link see and can download a smaller copy, '
        'without location or camera data.',
      ),
      findsOneWidget,
    );
    expect(find.text('The motion is not included.'), findsNothing);
    // Nothing of the sheet goes into the app's saved state.
    expect(
      tester.widget<TextField>(find.byType(TextField)).restorationId,
      isNull,
    );
    await tester.enterText(find.byType(TextField), _password);
    await tap(tester, 'Create link');

    expect(links.bodies.single['password'], _password);
    final expires = DateTime.parse(
      links.bodies.single['expires_at']! as String,
    );
    expect(expires.difference(DateTime.now()).inHours, closeTo(168, 1));
    expect(find.widgetWithText(FilledButton, 'Send link'), findsOneWidget);
    expect(find.widgetWithText(OutlinedButton, 'Copy link'), findsOneWidget);

    await tap(tester, 'Send link');
    expect(sharer.sent, [_url]);
    await tap(tester, 'Copy link');
    expect(copied, [_url]);
    expect(find.text('Link copied'), findsOneWidget);

    expect(logged.join(), isNot(contains('secret-token')));
    expect(logged.join(), isNot(contains(_password)));
  });

  testWidgets('an_unsent_link_is_not_lost_to_a_tap_beside_the_sheet', (
    tester,
  ) async {
    await open(tester);
    await openSheet(tester);
    await tap(tester, 'Create link');
    sharer.dismiss = true;
    await tap(tester, 'Send link');

    await tester.tapAt(const Offset(10, 10));
    await tester.pumpAndSettle();
    expect(find.text('Send link'), findsOneWidget);

    // Back and Close do leave.
    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();
    expect(find.text('Send link'), findsNothing);

    await openSheet(tester);
    expect(find.textContaining('cannot be shown again'), findsOneWidget);
    expect(find.textContaining('Expires'), findsOneWidget);
    expect(find.byType(TextField), findsNothing);
    await tap(tester, 'End link');
    expect(links.live, isEmpty);
    expect(find.text('Link ended'), findsOneWidget);
    expect(find.text('Create link'), findsOneWidget);
  });

  testWidgets('a_tap_beside_closes_once_the_link_was_copied', (tester) async {
    await open(tester);
    await openSheet(tester);
    await tap(tester, 'Create link');
    await tap(tester, 'Copy link');
    await tester.tapAt(const Offset(10, 10));
    await tester.pumpAndSettle();
    expect(find.text('Copy link'), findsNothing);
  });

  testWidgets('without_a_share_sheet_copy_is_primary', (tester) async {
    sharer.available = false;
    await open(tester, motion: true);
    await openSheet(tester);
    expect(find.text('The motion is not included.'), findsOneWidget);
    await tap(tester, 'Create link');
    expect(find.text('Send link'), findsNothing);
    expect(find.widgetWithText(FilledButton, 'Copy link'), findsOneWidget);
  });

  testWidgets('a_full_bar_on_a_small_phone_keeps_the_date_readable', (
    tester,
  ) async {
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final inBar = find.descendant(
      of: find.byType(AppBar),
      matching: find.text('Apr 5, 2026'),
    );
    for (final (width, below) in [(320.0, true), (390.0, false)]) {
      await tester.pumpWidget(const SizedBox());
      tester.view.physicalSize = Size(width, 700);
      await open(tester, copies: true);
      expect(find.byTooltip('Share link'), findsOneWidget);
      expect(find.text('Apr 5, 2026'), findsOneWidget);
      expect(inBar, below ? findsNothing : findsOneWidget);
    }
  });

  testWidgets('offline_says_so_and_tries_again', (tester) async {
    await open(tester);
    links.offline = true;
    await openSheet(tester);
    expect(find.textContaining('No connection'), findsOneWidget);
    expect(find.text('Create link'), findsNothing);
    links.offline = false;
    await tap(tester, 'Try again');
    expect(find.text('Create link'), findsOneWidget);
  });

  testWidgets('a_lost_answer_says_the_link_may_exist', (tester) async {
    await open(tester);
    await openSheet(tester);
    links.loseCreateAnswer = true;
    await tap(tester, 'Create link');
    expect(find.textContaining('may have been made'), findsOneWidget);
    expect(find.textContaining('end it here'), findsOneWidget);
    // The list, read again, has it.
    expect(find.text('End link'), findsOneWidget);
  });

  for (final (language, open_, create, rule) in const [
    (
      StubeLanguage.english,
      'Share link',
      'Create link',
      'At least 12 characters',
    ),
    (
      StubeLanguage.german,
      'Link teilen',
      'Link erstellen',
      'Mindestens 12 Zeichen',
    ),
  ]) {
    testWidgets('a_short_password_is_the_fields_error_in_${language.name}', (
      tester,
    ) async {
      await open(tester, language: language);
      await tester.tap(find.byTooltip(open_));
      await tester.pumpAndSettle();
      InputDecoration field() =>
          tester.widget<TextField>(find.byType(TextField)).decoration!;
      expect(field().helperText, rule);
      expect(field().errorText, isNull);

      await tester.enterText(find.byType(TextField), 'elevenchars');
      await tap(tester, create);
      expect(field().errorText, rule);
      expect(links.bodies, isEmpty);
      expect(find.text('elevenchars'), findsOneWidget);

      await tester.enterText(find.byType(TextField), 'twelve-chars');
      await tester.pumpAndSettle();
      expect(field().errorText, isNull);
      await tap(tester, create);
      expect(links.bodies.single['password'], 'twelve-chars');
    });
  }

  testWidgets('a_typed_password_is_not_lost_to_a_tap_beside_the_sheet', (
    tester,
  ) async {
    await open(tester);
    await openSheet(tester);
    await tester.enterText(find.byType(TextField), 'abc');
    await tester.pumpAndSettle();
    await tester.tapAt(const Offset(10, 10));
    await tester.pumpAndSettle();
    expect(find.text('Create link'), findsOneWidget);

    // Nothing typed, nothing to lose.
    await tester.enterText(find.byType(TextField), '');
    await tester.pumpAndSettle();
    await tester.tapAt(const Offset(10, 10));
    await tester.pumpAndSettle();
    expect(find.text('Create link'), findsNothing);
  });

  testWidgets('a_refusal_keeps_the_form_and_the_password', (tester) async {
    links.live['old'] = false;
    links.refuse = true;
    await open(tester);
    await openSheet(tester);
    await tap(tester, 'New link');
    await tester.enterText(find.byType(TextField), _password);
    await tap(tester, 'Create link');
    expect(find.text('The link could not be made.'), findsOneWidget);
    expect(
      tester.widget<TextField>(find.byType(TextField)).controller!.text,
      _password,
    );
  });
}
