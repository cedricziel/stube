import 'dart:convert';
import 'dart:io';

import 'package:flutter/gestures.dart' show kSecondaryButton;
import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart' show LogicalKeyboardKey;
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_module/stube_module.dart' show SaveDialog;
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/album_session.dart';
import 'support/bundled_font.dart';
import 'support/jpeg_fixtures.dart';

const _album = 'stube:photos:album:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c401';
const _other = 'stube:photos:album:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c402';
const _account = 'stube:identity:account:alex';
const _robin = 'stube:identity:account:robin';
const _asset = 'stube:photos:asset:00000000-0000-7000-8000-00000000000';

class _Picker implements SaveDialog {
  @override
  Future<Directory> createScratchDirectory() =>
      Directory.systemTemp.createTemp('album-selection-zip');

  @override
  Future<bool> save({required String sourcePath}) async => false;
}

void main() {
  late Directory locks;
  setUpAll(() async {
    TestWidgetsFlutterBinding.ensureInitialized();
    await loadBundledFont();
  });
  setUp(() => locks = Directory.systemTemp.createTempSync('album-selection'));
  tearDown(() => locks.deleteSync(recursive: true));

  Future<void> settle(WidgetTester tester) async {
    for (var i = 0; i < 6; i++) {
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 5)),
      );
      await tester.pump(const Duration(milliseconds: 100));
    }
  }

  /// Opens one album with a photo per entry of [addedBy] (null where the server names
  /// nobody). The returned list holds what was posted.
  Future<List<(String, Object?)>> open(
    WidgetTester tester, {
    String role = 'owner',
    List<String?> addedBy = const [null, null, null],
    Size size = const Size(390, 844),
    double textScale = 1,
    SaveDialog? dialog,
    List<String> skipped = const [],
    int removeStatus = 200,
    VoidCallback? onBack,
  }) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = size;
    tester.platformDispatcher.textScaleFactorTestValue = textScale;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    final posts = <(String, Object?)>[];
    final removed = <String>{};
    http.Response json(Object body, [int status = 200]) => http.Response(
      jsonEncode(body),
      status,
      headers: {
        'content-type': status == 200
            ? 'application/json'
            : 'application/problem+json',
      },
    );
    Map<String, Object?> summary(String id, String title) => {
      'count': addedBy.length,
      'description': '',
      'id': id,
      'role': 'owner',
      'shared': false,
      'title': title,
      'updated_at': '2026-07-20T00:00:00Z',
    };
    final client = MockClient((request) async {
      final path = request.url.path;
      if (path.contains('/thumbnail/')) {
        return http.Response.bytes(jpegBaseline420, 200);
      }
      if (request.method == 'POST') {
        final body = jsonDecode(request.body) as Map<String, Object?>;
        posts.add((path, body['assets']));
        final assets = (body['assets']! as List).cast<String>();
        if (path.endsWith('/assets/remove')) {
          if (removeStatus != 200) {
            return json({
              'type': 'urn:stube:problem:unavailable',
              'title': 'Try again in a moment',
              'status': removeStatus,
            }, removeStatus);
          }
          removed.addAll(assets.where((id) => !skipped.contains(id)));
          return json({
            'removed': [
              for (final id in assets)
                if (!skipped.contains(id)) id,
            ],
            'skipped': [
              for (final id in assets)
                if (skipped.contains(id)) {'id': id, 'reason': 'not-found'},
            ],
          });
        }
        if (path.endsWith('/assets')) {
          return json({
            'added': [
              for (final id in assets)
                if (!skipped.contains(id)) id,
            ],
            'skipped': [
              for (final id in assets)
                if (skipped.contains(id)) {'id': id, 'reason': 'forbidden'},
            ],
          });
        }
        return http.Response('', 404);
      }
      if (path == '/api/photos/v1/albums') {
        return json({
          'items': [summary(_other, 'Winter')],
          'next_cursor': null,
        });
      }
      if (path.endsWith('/assets')) {
        return json({
          'items': [
            for (final (index, adder) in addedBy.indexed)
              if (!removed.contains('$_asset${index + 1}'))
                {
                  'archived': false,
                  'favourite': false,
                  'has_motion': false,
                  'id': '$_asset${index + 1}',
                  'kind': 'photo',
                  'taken_local': '2026-07-1${index}T10:00:00',
                  'thumb_v': 'v1',
                  'added_by': ?adder,
                },
          ],
          'next_cursor': null,
        });
      }
      if (path.endsWith('/albums/${_album.split(':').last}')) {
        return json({
          ...summary(_album, 'Summer'),
          'created_at': '2026-01-01T00:00:00Z',
          'revision': 1,
          'role': role,
          'sort': 'taken_desc',
        });
      }
      return http.Response('', 404);
    });
    addTearDown(client.close);
    final session = await albumSession(
      tester,
      accountId: _account,
      locks: locks,
    );
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: Scaffold(
          body: OwnerAlbumContentsView(
            fillsPage: true,
            album: PhotosAlbumSummary(
              count: addedBy.length,
              description: '',
              id: _album,
              role: role,
              shared: role != 'owner',
              title: 'Summer',
              updatedAt: DateTime.utc(2026, 7, 20),
            ),
            copies: dialog == null
                ? null
                : PhotosSendCopyService(
                    sharer: const SharePlusCopySharer(),
                    archiveDialog: dialog,
                  ),
            session: session,
            httpClient: client,
            isSessionActive: (_) => true,
            onAuthenticationFailure: (_) async {},
            retryDeadline: (_) => null,
            onRetryAfter: (_, _) {},
            onBack: onBack ?? () {},
          ),
        ),
      ),
    );
    await settle(tester);
    return posts;
  }

  Finder tile(int number) => find.byWidgetPredicate(
    (w) => w is StubeMediaTile && w.item.id == '$_asset$number',
  );

  Future<void> tap(WidgetTester tester, Finder finder) async {
    await tester.ensureVisible(finder);
    await tester.pump();
    await tester.tap(finder);
    await settle(tester);
  }

  /// The action of the selection row, by the name a screen reader says.
  Finder action(String label) => find.ancestor(
    of: find.byWidgetPredicate(
      (w) => w is Text && (w.semanticsLabel ?? w.data) == label,
    ),
    matching: find.byType(TextButton),
  );

  bool enabled(WidgetTester tester, String label) =>
      tester.widget<TextButton>(action(label)).onPressed != null;

  Future<void> select(WidgetTester tester, List<int> numbers) async {
    await tap(tester, find.byTooltip('More actions'));
    await tap(tester, find.text('Select photos'));
    for (final number in numbers) {
      await tap(tester, tile(number));
    }
  }

  testWidgets('tapping selects instead of opening, and Close ends it', (
    tester,
  ) async {
    await open(tester);
    await select(tester, [1, 2]);

    expect(find.text('2 selected'), findsOneWidget);
    expect(find.byType(PhotosLibraryStillPreview), findsNothing);
    await tap(tester, tile(2));
    expect(find.text('1 selected'), findsOneWidget);

    await tap(tester, find.byTooltip('Cancel'));
    expect(find.textContaining('selected'), findsNothing);
    expect(
      tester.widget<StubeMediaGrid>(find.byType(StubeMediaGrid)).selectionMode,
      isFalse,
    );
  });

  testWidgets('the actions are one row below the photos', (tester) async {
    await open(tester, size: const Size(320, 640), textScale: 2);
    await select(tester, [1, 2]);

    expect(tester.getTopLeft(find.byTooltip('Cancel')).dy, lessThan(100));
    final add = tester.getRect(action('Add to album'));
    final remove = tester.getRect(action('Remove from album'));
    expect(add.top, remove.top);
    expect(add.bottom, lessThanOrEqualTo(640));
    expect(
      tester.getRect(find.byType(StubeMediaGrid)).bottom,
      lessThanOrEqualTo(add.top),
    );
  });

  testWidgets('a long press starts choosing with that photo', (tester) async {
    await open(tester);

    await tester.longPress(tile(2));
    await settle(tester);

    expect(find.text('1 selected'), findsOneWidget);
    expect(find.byType(PhotosLibraryStillPreview), findsNothing);
    // While choosing it does what a tap does.
    await tester.longPress(tile(1));
    await settle(tester);
    expect(find.text('2 selected'), findsOneWidget);
  });

  testWidgets('choosing is a named action for screen readers', (tester) async {
    final semantics = tester.ensureSemantics();
    await open(tester);
    const select = CustomSemanticsAction(label: 'Select');
    final node = tester.getSemantics(tile(1));
    expect(
      node.getSemanticsData().customSemanticsActionIds,
      contains(CustomSemanticsAction.getIdentifier(select)),
    );

    node.owner!.performAction(
      node.id,
      SemanticsAction.customAction,
      CustomSemanticsAction.getIdentifier(select),
    );
    await settle(tester);

    expect(find.text('1 selected'), findsOneWidget);
    semantics.dispose();
  });

  group('the menu of a photo', () {
    Future<void> rightClick(WidgetTester tester, int number) async {
      await tester.tap(tile(number), buttons: kSecondaryButton);
      await settle(tester);
    }

    List<String> offered(WidgetTester tester) => [
      for (final item in tester.widgetList<PopupMenuItem<VoidCallback>>(
        find.byType(PopupMenuItem<VoidCallback>),
      ))
        tester
            .widget<Text>(
              find.descendant(
                of: find.byWidget(item),
                matching: find.byType(Text),
              ),
            )
            .data!,
    ];
    Finder entry(String label) =>
        find.widgetWithText(PopupMenuItem<VoidCallback>, label);

    testWidgets('offers the actions of the bar for that photo', (tester) async {
      await open(tester, dialog: _Picker());

      await rightClick(tester, 2);

      expect(offered(tester), [
        'Open',
        'Select',
        'Share',
        'Add to album',
        'Remove from album',
      ]);
      await tap(tester, entry('Select'));
      expect(find.text('1 selected'), findsOneWidget);
    });

    testWidgets('opens by keyboard on the photo that has the focus', (
      tester,
    ) async {
      await open(tester, size: const Size(1200, 800));
      Focus.of(
        tester.element(
          find.descendant(of: tile(1), matching: find.byType(Stack)).first,
        ),
      ).requestFocus();
      await tester.pump();

      await tester.sendKeyEvent(LogicalKeyboardKey.contextMenu);
      await settle(tester);
      expect(entry('Select'), findsOneWidget);
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await settle(tester);

      expect(entry('Select'), findsNothing);
      expect(tile(1), findsOneWidget);
    });

    testWidgets('of a chosen photo acts on all chosen ones', (tester) async {
      final posts = await open(tester, dialog: _Picker());
      await select(tester, [1, 2]);

      await rightClick(tester, 1);
      expect(offered(tester), [
        'Share',
        'Add to album',
        'Save ZIP to Files',
        'Remove from album',
      ]);
      await tap(tester, entry('Remove from album'));
      await tap(tester, find.widgetWithText(TextButton, 'Remove'));

      expect(posts.single.$2, ['${_asset}1', '${_asset}2']);
    });

    testWidgets('of another photo takes out that one and keeps the choice', (
      tester,
    ) async {
      final posts = await open(tester);
      await select(tester, [1, 2]);

      await rightClick(tester, 3);
      await tap(tester, entry('Remove from album'));
      expect(
        find.text('Remove 1 photo from “Summer”? It stays in your library.'),
        findsOneWidget,
      );
      await tap(tester, find.widgetWithText(TextButton, 'Remove'));

      expect(posts.single.$2, ['${_asset}3']);
      expect(find.text('2 selected'), findsOneWidget);
    });

    testWidgets('keeps the choice when the question is answered with no', (
      tester,
    ) async {
      final posts = await open(tester);
      await select(tester, [1, 2]);
      await rightClick(tester, 3);
      await tap(tester, entry('Remove from album'));

      await tap(tester, find.text('Cancel'));

      expect(posts, isEmpty);
      expect(find.text('2 selected'), findsOneWidget);
    });

    testWidgets('Escape answers the question and not the album', (
      tester,
    ) async {
      var left = false;
      await open(tester, onBack: () => left = true);
      await rightClick(tester, 3);
      await tap(tester, entry('Remove from album'));

      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await settle(tester);

      expect(find.textContaining('Remove 1 photo'), findsNothing);
      expect(left, isFalse);
    });

    testWidgets('offers a person who may only look no change', (tester) async {
      await open(
        tester,
        role: 'viewer',
        addedBy: [_robin, _robin],
        dialog: _Picker(),
      );

      await rightClick(tester, 1);

      expect(offered(tester), ['Open', 'Select']);
    });
  });

  testWidgets('Escape ends the selection and keeps the album open', (
    tester,
  ) async {
    await open(tester, size: const Size(1200, 800));
    await select(tester, [1]);

    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await settle(tester);

    expect(find.textContaining('selected'), findsNothing);
  });

  testWidgets('the owner takes the chosen photos out in one request', (
    tester,
  ) async {
    final posts = await open(tester);
    await select(tester, [1, 2]);

    await tap(tester, action('Remove from album'));
    expect(
      find.text('Remove 2 photos from “Summer”? They stay in your library.'),
      findsOneWidget,
    );
    expect(posts, isEmpty);
    await tap(tester, find.widgetWithText(TextButton, 'Remove'));

    expect(posts, hasLength(1));
    expect(posts.single.$1, endsWith('/assets/remove'));
    expect(posts.single.$2, ['${_asset}1', '${_asset}2']);
    expect(find.text('Removed 2 photos from Summer'), findsOneWidget);
    expect(find.textContaining('selected'), findsNothing);
    expect(tile(1), findsNothing);
    expect(tile(3), findsOneWidget);
  });

  testWidgets('what the server left in the album stays chosen', (tester) async {
    await open(tester, skipped: ['${_asset}2']);
    await select(tester, [1, 2]);
    await tap(tester, action('Remove from album'));
    await tap(tester, find.widgetWithText(TextButton, 'Remove'));

    expect(
      find.text('Removed 1 photo from Summer. 1 could not be removed.'),
      findsOneWidget,
    );
    expect(tile(1), findsNothing);
    expect(find.text('1 selected'), findsOneWidget);
    expect(tester.widget<StubeMediaTile>(tile(2)).selected, isTrue);
  });

  testWidgets('what could not be added stays chosen', (tester) async {
    await open(tester, skipped: ['${_asset}3']);
    await select(tester, [1, 3]);
    await tap(tester, action('Add to album'));
    await tap(tester, find.text('Add'));
    await tap(tester, find.byType(BackButton));

    expect(find.text('1 selected'), findsOneWidget);
    expect(tester.widget<StubeMediaTile>(tile(3)).selected, isTrue);
  });

  testWidgets('a failed removal keeps the selection', (tester) async {
    await open(tester, removeStatus: 503);
    await select(tester, [1, 2]);
    await tap(tester, action('Remove from album'));
    await tap(tester, find.widgetWithText(TextButton, 'Remove'));

    expect(find.text('Try again in a moment'), findsOneWidget);
    await tap(tester, find.widgetWithText(TextButton, 'Cancel'));
    expect(find.text('2 selected'), findsOneWidget);
  });

  testWidgets('in another’s album only the own photos can be acted on', (
    tester,
  ) async {
    await open(
      tester,
      role: 'contributor',
      addedBy: const [_account, _robin, _account],
    );
    await select(tester, [1, 3]);
    expect(enabled(tester, 'Add to album'), isTrue);
    expect(enabled(tester, 'Remove from album'), isTrue);

    await tap(tester, tile(2));

    expect(find.text('3 selected'), findsOneWidget);
    expect(enabled(tester, 'Add to album'), isFalse);
    expect(enabled(tester, 'Remove from album'), isFalse);
    expect(
      find.text(
        'Only photos you added can be removed or added to another album.',
      ),
      findsOneWidget,
    );
  });

  testWidgets('the owner may remove another’s photo but not add it on', (
    tester,
  ) async {
    await open(tester, addedBy: const [null, _robin, null]);
    await select(tester, [1, 2]);

    expect(enabled(tester, 'Add to album'), isFalse);
    expect(
      find.text('Only your own photos can be added to another album.'),
      findsOneWidget,
    );
    await tap(tester, action('Remove from album'));
    expect(
      find.text(
        'Remove 2 photos from “Summer”? They stay in the library of whoever '
        'added them.',
      ),
      findsOneWidget,
    );
  });

  testWidgets('the chosen photos go into another album', (tester) async {
    final posts = await open(tester);
    await select(tester, [1, 3]);

    await tap(tester, action('Add to album'));
    // The one destination's button.
    await tap(tester, find.text('Add'));

    expect(posts.single.$1, endsWith('${_other.split(':').last}/assets'));
    expect(posts.single.$2, ['${_asset}1', '${_asset}3']);
    await tap(tester, find.byType(BackButton));
    expect(find.text('2 selected'), findsOneWidget);
  });

  testWidgets('two or more can be saved as a ZIP where Files is offered', (
    tester,
  ) async {
    await open(tester, dialog: _Picker());
    await select(tester, [1]);
    expect(action('Save ZIP to Files'), findsNothing);

    await tap(tester, tile(2));
    await tap(tester, action('Save ZIP to Files'));

    expect(find.textContaining('the 2 selected items'), findsOneWidget);
  });

  testWidgets('the selection fits large text on a narrow phone', (
    tester,
  ) async {
    await open(
      tester,
      size: const Size(320, 640),
      textScale: 2,
      dialog: _Picker(),
      addedBy: const [null, _robin, null],
    );
    await select(tester, [1, 2]);
    expect(tester.takeException(), isNull);
    // What has no room in the row is under More.
    if (action('Remove from album').evaluate().isEmpty) {
      await tap(tester, find.byTooltip('More'));
    }
    await tap(
      tester,
      action('Remove from album').evaluate().isEmpty
          ? find.text('Remove from album')
          : action('Remove from album'),
    );
    expect(tester.takeException(), isNull);
  });
}
