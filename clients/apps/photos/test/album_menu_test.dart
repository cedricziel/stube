import 'dart:convert';
import 'dart:io';

import 'package:flutter/gestures.dart' show kSecondaryButton;
import 'package:flutter/services.dart' show LogicalKeyboardKey;
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/album_session.dart';

const _album = 'stube:photos:album:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c401';
const _alex = 'stube:core:account:00000000-0000-7000-8000-00000000000a';

/// The album list over a synthetic server with one album, which this person holds as [role].
void main() {
  late Directory locks;
  setUp(() => locks = Directory.systemTemp.createTempSync('album-menu'));
  tearDown(() => locks.deleteSync(recursive: true));

  Future<void> settle(WidgetTester tester) async {
    for (var i = 0; i < 8; i++) {
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 5)),
      );
      await tester.pump(const Duration(milliseconds: 100));
    }
  }

  Future<void> open(
    WidgetTester tester, {
    required String role,
    bool gone = false,
  }) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(390, 844);
    addTearDown(tester.view.reset);
    final summary = {
      'count': 0,
      'description': '',
      'id': _album,
      'role': role,
      'shared': role != 'owner',
      if (role != 'owner') 'owner': _alex,
      'title': 'Summer',
      'updated_at': '2026-07-20T00:00:00Z',
    };
    http.Response json(Object body, [int status = 200]) => http.Response(
      jsonEncode(body),
      status,
      headers: {
        'content-type': status == 200
            ? 'application/json'
            : 'application/problem+json',
      },
    );
    final client = MockClient((request) async {
      final path = request.url.path;
      if (path == '/api/photos/v1/albums') {
        final shared = request.url.queryParameters['filter'] == 'shared';
        return json({
          'items': [if (shared == (role != 'owner')) summary],
          'next_cursor': null,
        });
      }
      if (path.startsWith('/api/photos/v1/albums/') && gone) {
        return json({
          'type': 'urn:stube:problem:not-found',
          'title': 'Not found',
          'status': 404,
        }, 404);
      }
      if (path.endsWith('/albums/${_album.split(':').last}')) {
        return json({
          ...summary,
          'created_at': '2026-01-01T00:00:00Z',
          'revision': 1,
          'sort': 'taken_desc',
          if (role != 'viewer')
            'audience': {'everyone': false, 'accounts': <String>[]},
        });
      }
      return json({
        'items': [
          if (path == '/api/v1/shares')
            {
              'id': 'stube:core:share:1',
              'object': {
                'id': _album,
                'type': 'photos/album',
                'title': 'Summer',
                'icon': 'album',
                'updated_at': '2026-01-01T00:00:00Z',
              },
              'subject': _alex,
              'role': role,
              'created_by': _alex,
              'created_at': '2026-01-01T00:00:00Z',
            },
        ],
        'next_cursor': null,
      });
    });
    addTearDown(client.close);
    final session = await albumSession(tester, accountId: _alex, locks: locks);
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: Scaffold(
          body: OwnerAlbumsSection(
            fillsPage: true,
            session: session,
            httpClient: client,
            isSessionActive: (_) => true,
            onAuthenticationFailure: (_) async {},
            retryDeadline: (_) => null,
            onRetryAfter: (_, _) {},
          ),
        ),
      ),
    );
    await settle(tester);
  }

  final card = find.text('Summer');
  Finder entry(String label) =>
      find.widgetWithText(PopupMenuItem<VoidCallback>, label);
  Future<void> rightClick(WidgetTester tester) async {
    await tester.tap(card, buttons: kSecondaryButton);
    await settle(tester);
  }

  Future<void> choose(WidgetTester tester, String label) async {
    await tester.tap(entry(label));
    await settle(tester);
  }

  void expectOffered(List<String> labels) {
    expect(
      find.byType(PopupMenuItem<VoidCallback>),
      findsNWidgets(labels.length),
    );
    for (final label in labels) {
      expect(entry(label), findsOneWidget);
    }
  }

  testWidgets('its owner adds, shares and edits from the list', (tester) async {
    await open(tester, role: 'owner');

    await rightClick(tester);

    expectOffered(['Open', 'Add photos', 'Share album', 'Edit album']);
    await choose(tester, 'Edit album');
    expect(find.text('Save'), findsOneWidget);
    await tester.tap(find.byTooltip('Back to Albums'));
    await settle(tester);
    expect(card, findsOneWidget);
  });

  testWidgets('sharing opens the page of who can see the album', (
    tester,
  ) async {
    await open(tester, role: 'owner');
    await rightClick(tester);

    await choose(tester, 'Share album');

    expect(find.text('Share “Summer”'), findsOneWidget);
  });

  testWidgets('a person who may only look can only open and leave', (
    tester,
  ) async {
    await open(tester, role: 'viewer');
    await rightClick(tester);

    expectOffered(['Open', 'Leave album']);
    await choose(tester, 'Leave album');

    expect(find.byType(SharedAlbumLeave), findsOneWidget);
  });

  testWidgets('a person who may add adds from the list', (tester) async {
    await open(tester, role: 'contributor');
    await rightClick(tester);

    expectOffered(['Open', 'Add photos', 'Leave album']);
    await choose(tester, 'Add photos');

    expect(find.widgetWithText(AppBar, 'Add photos'), findsOneWidget);
  });

  testWidgets('an album that is gone says so and does nothing', (tester) async {
    await open(tester, role: 'viewer', gone: true);
    await rightClick(tester);

    await choose(tester, 'Leave album');

    expect(find.byType(OwnerAlbumContentsView), findsOneWidget);
    expect(find.byType(SharedAlbumLeave), findsNothing);
  });

  testWidgets('press and hold opens the menu, and a tap the album', (
    tester,
  ) async {
    await open(tester, role: 'owner');

    await tester.longPress(card);
    await settle(tester);
    expect(entry('Share album'), findsOneWidget);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await settle(tester);
    expect(find.byType(OwnerAlbumContentsView), findsNothing);

    await tester.tap(card);
    await settle(tester);
    expect(find.byType(OwnerAlbumContentsView), findsOneWidget);
  });
}
