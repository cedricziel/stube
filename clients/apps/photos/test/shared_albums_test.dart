import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_module/stube_module.dart' show SaveDialog;
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/album_list_line.dart';
import 'support/album_session.dart';
import 'support/app_fixture.dart';
import 'support/send_copy_fixture.dart';

const _album = 'stube:photos:album:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';
const _photo = 'stube:photos:asset:00000000-0000-7000-8000-000000000001';
const _alex = 'stube:core:account:00000000-0000-7000-8000-00000000000a';
const _bea = 'stube:core:account:00000000-0000-7000-8000-00000000000b';
const _everyone = 'stube:core:household:00000000-0000-7000-8000-0000000000ff';
const _png =
    'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABAQMAAAAl21bKAAAAA1BMVEX/AAAZ4gk3AAAACklEQVQI12NgAAAAAgAB4iG8MwAAAABJRU5ErkJggg==';

const _stamp = r'\d{4}-\d\d-\d\d \d\d\.\d\d\.\d\d\.zip';

final _zip = [
  80,
  75,
  3,
  4,
  ...utf8.encode('location'),
  80,
  75,
  5,
  6,
  ...List.filled(18, 0),
];

class _Picker implements SaveDialog {
  _Picker(this.root);
  final Directory root;
  Directory? folder;
  List<int>? received;
  String? name;
  String mode = '';
  @override
  Future<Directory> createScratchDirectory() async {
    final scratch = folder = await root.createTemp();
    // A folder that is gone: the ZIP cannot be written.
    if (mode == 'write') await scratch.delete();
    return scratch;
  }

  @override
  Future<bool> save({required String sourcePath}) async {
    received = await File(sourcePath).readAsBytes();
    name = sourcePath.split(Platform.pathSeparator).last;
    if (mode == 'error') throw const FileSystemException();
    return mode != 'cancel';
  }
}

/// The server as Bea sees it: Alex shared one album with her.
class _Home {
  final requests = <http.Request>[];

  /// Who the album is shared with.
  List<String> subjects = [_bea];

  /// Holds back the end of a share.
  Completer<void>? leaveGate;

  String mode = '';
  Completer<void>? gate;
  bool active = true;
  bool membersFail = false;
  bool originalGone = false;

  /// A server from before a household share could be left.
  bool cannotLeave = false;

  /// Whether leaving the household share fails for now.
  bool leaveFails = false;

  /// Whether the person the album belongs to has left the household.
  bool ownerGone = false;

  /// Whether the person has an album of their own.
  bool owns = true;

  /// Whether that album is shared with someone.
  bool ownIsShared = true;

  late final http.Client client = MockClient((request) async {
    requests.add(request);
    final path = request.url.path;
    const downloads = '/api/photos/v1/downloads';
    final address = '$downloads/${'a' * 43}';
    if (path == downloads) {
      return http.Response(
        jsonEncode({
          'download': address,
          'items': mode == 'empty' ? 0 : 1,
          'bytes': 32,
          'name': 'Hillside.zip',
        }),
        201,
      );
    }
    if (path == address) {
      await gate?.future;
      if (mode == 'denied') return _problem('Gone', 404);
      return http.Response.bytes(
        mode == 'truncated' ? _zip.sublist(0, 10) : _zip,
        200,
        headers: {'content-type': 'application/zip'},
      );
    }
    final query = request.url.queryParameters;
    final visible = subjects.isNotEmpty;
    if (request.method == 'DELETE' && path.startsWith('/api/v1/shares/')) {
      await leaveGate?.future;
      subjects = [
        for (final subject in subjects)
          if (!path.endsWith(subject.split(':').last)) subject,
      ];
      return http.Response('', 204);
    }
    if (request.method == 'POST' && path.endsWith('/leave')) {
      await leaveGate?.future;
      if (cannotLeave) return _problem('Not found', 404);
      if (leaveFails) return _problem('Not now', 503);
      final share = path.split('/')[4];
      subjects = [
        for (final subject in subjects)
          if (!share.endsWith(subject.split(':').last)) subject,
      ];
      return http.Response('', 204);
    }
    if (path == '/api/v1/household/members') {
      if (membersFail) return _problem('Not now', 503);
      return _page([
        if (!ownerGone)
          {
            'id': _alex,
            'username': 'alex',
            'display_name': 'Alex',
            'email': null,
            'role': 'owner',
          },
        {
          'id': _bea,
          'username': 'bea',
          'display_name': 'Bea',
          'email': null,
          'role': 'member',
        },
      ]);
    }
    if (path == '/api/v1/shares') {
      return _page([
        for (final subject in subjects)
          {
            'id': 'stube:core:share:${subject.split(':').last}',
            'object': {
              'id': _album,
              'type': 'photos/album',
              'title': 'Hillside',
              'icon': 'album',
              'updated_at': '2026-01-01T00:00:00Z',
              'deep_link': '/photos/albums/x',
            },
            'subject': subject,
            'role': 'viewer',
            'created_at': '2026-01-01T00:00:00Z',
          },
      ]);
    }
    if (path == '/api/photos/v1/albums') {
      return _page([
        if (query['filter'] == 'shared' && visible) _summary,
        if (query['filter'] == 'owned' && owns)
          {
            ..._summary,
            'title': 'Mine',
            'role': 'owner',
            'owner': _bea,
            'shared': ownIsShared,
          },
      ]);
    }
    if (!visible) return _problem('Not found', 404);
    if (path.endsWith('/thumbnail/thumb') ||
        path.endsWith('/thumbnail/preview')) {
      return http.Response.bytes(base64Decode(_png), 200);
    }
    if (path.endsWith('/original')) {
      return originalGone
          ? _problem('Not found', 404)
          : http.Response.bytes(
              base64Decode(_png),
              200,
              headers: {
                'content-disposition':
                    'attachment; filename="2026-01-01_000000.png"; '
                    "filename*=UTF-8''2026-01-01_000000.png",
              },
            );
    }
    if (path.endsWith('/assets')) {
      return _page([
        {
          'archived': false,
          'favourite': false,
          'has_motion': false,
          'id': _photo,
          'kind': 'photo',
          'taken_local': '2026-01-01T00:00:00',
          'thumb_v': 'v1',
        },
      ]);
    }
    return _json({
      ..._summary,
      'revision': 1,
      'sort': 'taken_desc',
      'created_at': '2026-01-01T00:00:00Z',
    });
  });

  static const _summary = {
    'count': 1,
    'description': '',
    'id': _album,
    'owner': _alex,
    'role': 'viewer',
    'shared': true,
    'title': 'Hillside',
    'updated_at': '2026-01-01T00:00:00Z',
  };

  static http.Response _json(Object body) => http.Response(
    jsonEncode(body),
    200,
    headers: {'content-type': 'application/json'},
  );

  static http.Response _page(List<Object> items) =>
      _json({'items': items, 'next_cursor': null});

  static http.Response _problem(String title, int status) => http.Response(
    jsonEncode({
      'type': status == 404
          ? 'urn:stube:problem:not-found'
          : 'urn:stube:problem:unavailable',
      'title': title,
      'status': status,
    }),
    status,
    headers: {'content-type': 'application/problem+json'},
  );
}

void main() {
  late Directory locks;
  late _Home home;
  final visible = ValueNotifier(true);

  setUp(() async {
    locks = await Directory.systemTemp.createTemp('shared-albums');
    home = _Home();
    visible.value = true;
  });

  tearDown(() async {
    home.client.close();
    await locks.delete(recursive: true);
  });

  Future<void> show(
    WidgetTester tester, {
    String? link,
    List<String>? add,
    PhotosSendCopyService? copies,
  }) async {
    final session = await albumSession(tester, accountId: _bea, locks: locks);
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: Scaffold(
          body: ValueListenableBuilder<bool>(
            valueListenable: visible,
            builder: (_, enabled, child) =>
                TickerMode(enabled: enabled, child: child!),
            child: SingleChildScrollView(
              child: OwnerAlbumsSection(
                openAlbumId: link,
                addAssetIds: add,
                copies: copies,
                session: session,
                httpClient: home.client,
                isSessionActive: (_) => home.active,
                onAuthenticationFailure: (_) async {},
                retryDeadline: (_) => null,
                onRetryAfter: (_, _) {},
              ),
            ),
          ),
        ),
      ),
    );
    await settle(tester);
  }

  Future<void> tap(WidgetTester tester, Finder target) async {
    await tester.ensureVisible(target);
    await tester.pump();
    await tester.tap(target);
    await tester.pump();
    await settle(tester);
    // The viewer slides in and out over the album.
    await tester.pump(const Duration(seconds: 1));
  }

  Future<void> openShared(
    WidgetTester tester, {
    PhotosSendCopyService? copies,
  }) async {
    await show(tester, copies: copies);
    await tap(tester, find.text('Shared with me'));
    await tap(tester, find.text('Hillside'));
  }

  Iterable<String> changes() => home.requests
      .where((request) => request.method != 'GET')
      .map((request) => '${request.method} ${request.url.path}');

  Future<_Picker> prepare(WidgetTester tester) async {
    final picker = _Picker(locks);
    await openShared(
      tester,
      copies: PhotosSendCopyService(
        sharer: FakeSharer(),
        archiveDialog: picker,
      ),
    );
    await tap(tester, find.byTooltip('More actions'));
    await tap(tester, find.text('Save ZIP to Files'));
    expect(find.textContaining('location'), findsOneWidget);
    expect(changes(), isEmpty);
    return picker;
  }

  Future<void> start(WidgetTester tester, String result) async {
    await tap(tester, find.text('Prepare ZIP'));
    await settleOrFail(
      tester,
      done: () => find.textContaining(result).evaluate().isNotEmpty,
      what: result,
    );
  }

  testWidgets('album_save_visible_to_viewer album_zip_saved_then_cleaned', (
    tester,
  ) async {
    final picker = await prepare(tester);
    await start(tester, 'ZIP saved');
    expect(
      jsonDecode(home.requests.singleWhere((r) => r.method == 'POST').body),
      {'album': _album},
    );
    expect(picker.received, _zip);
    expect(picker.name, matches(RegExp('^Hillside $_stamp\$')));
    expect(picker.folder!.existsSync(), isFalse);
    expect(find.textContaining('_stube-skipped.txt'), findsOneWidget);
  });

  for (final mode in [
    'empty',
    'denied',
    'truncated',
    'write',
    'cancel',
    'error',
  ]) {
    testWidgets(
      'album_save_denied_or_empty album_zip_cancel_and_failure_clean_up $mode',
      (tester) async {
        home.mode = mode;
        final picker = await prepare(tester);
        picker.mode = mode;
        await start(tester, switch (mode) {
          'empty' => 'Nothing to save',
          'cancel' => 'Save cancelled',
          _ => 'Could not save',
        });
        expect(find.textContaining('ZIP saved'), findsNothing);
        expect(picker.received != null, ['cancel', 'error'].contains(mode));
        expect(picker.folder!.existsSync(), isFalse);
      },
    );
  }

  for (final leave in [false, true, null]) {
    testWidgets(
      leave == null
          ? 'album_zip_hidden_tab_never_opens_picker'
          : leave
          ? 'album_zip_stale_session_never_opens_picker'
          : 'album_save_cancel_is_not_success',
      (tester) async {
        home.gate = Completer<void>();
        final picker = await prepare(tester);
        await tap(tester, find.text('Prepare ZIP'));
        await settleOrFail(
          tester,
          done: () =>
              home.requests.any((r) => r.url.path.endsWith('/${'a' * 43}')),
          what: 'archive request',
        );
        if (leave == null) {
          visible.value = false;
          await tester.pump();
        } else if (leave) {
          home.active = false;
        } else {
          await tap(tester, find.text('Cancel'));
        }
        home.gate!.complete();
        await settleOrFail(
          tester,
          done: () => !picker.folder!.existsSync(),
          what: 'scratch cleanup',
        );
        expect(picker.received, isNull);
        expect(find.textContaining('ZIP saved'), findsNothing);
      },
    );
  }

  testWidgets('shared_with_me_lists_albums_with_their_owner', (tester) async {
    await show(tester);
    expect(find.text('Mine'), findsOneWidget);
    expect(find.text('Hillside'), findsNothing);

    await tap(tester, find.text('Shared with me'));
    expect(find.text('Hillside'), findsOneWidget);
    expect(find.text('Shared by Alex · 1 item'), findsOneWidget);
    expect(find.text('Mine'), findsNothing);
    expect(find.text('New album'), findsNothing);

    await tap(tester, find.text('My albums'));
    expect(find.text('Mine'), findsOneWidget);
    expect(find.text('Hillside'), findsNothing);
    expect(find.text('New album'), findsOneWidget);
  });

  testWidgets('my_albums_say_which_ones_are_shared', (tester) async {
    await show(tester);
    expect(find.text('1 item · Shared'), findsOneWidget);

    home.ownIsShared = false;
    await chooseRefreshAlbums(tester);
    await settle(tester);
    expect(find.text('1 item'), findsOneWidget);
  });

  testWidgets('without_own_albums_it_starts_on_the_shared_ones', (
    tester,
  ) async {
    home.owns = false;
    await show(tester);
    expect(find.text('Hillside'), findsOneWidget);
    expect(find.text('Shared by Alex · 1 item'), findsOneWidget);

    await tap(tester, find.text('My albums'));
    expect(find.text('No albums yet'), findsOneWidget);
    await chooseRefreshAlbums(tester);
    await settle(tester);
    expect(find.text('No albums yet'), findsOneWidget, reason: 'they chose it');
  });

  testWidgets('with_no_album_at_all_it_starts_on_my_albums', (tester) async {
    home
      ..owns = false
      ..subjects = [];
    await show(tester);
    expect(find.text('No albums yet'), findsOneWidget);

    home.subjects = [_bea];
    await chooseRefreshAlbums(tester);
    await settle(tester);
    expect(find.text('No albums yet'), findsOneWidget, reason: 'only at first');
  });

  testWidgets('no_shared_album_says_so', (tester) async {
    home.subjects = [];
    await show(tester);
    await tap(tester, find.text('Shared with me'));
    expect(find.text('Nothing shared with you yet'), findsOneWidget);
  });

  testWidgets('an_unknown_owner_name_does_not_hide_the_album', (tester) async {
    home.membersFail = true;
    await show(tester);
    await tap(tester, find.text('Shared with me'));
    expect(find.text('1 item'), findsOneWidget);
    await tap(tester, find.text('Hillside'));
    expect(find.byType(StubeMediaTile), findsOneWidget);
    expect(find.textContaining('Shared by'), findsNothing);
  });

  testWidgets('photos_are_added_to_own_albums_only', (tester) async {
    await show(tester, add: [_photo]);
    expect(find.text('Mine'), findsOneWidget);
    expect(find.text('Shared with me'), findsNothing);
  });

  testWidgets('viewer_has_no_edit_actions', (tester) async {
    await openShared(tester);
    expect(find.text('Shared by Alex · 1 item'), findsOneWidget);
    expect(find.byType(StubeMediaTile), findsOneWidget);
    expect(find.byTooltip('Edit album Hillside'), findsNothing);
    expect(find.byTooltip('Share album Hillside'), findsNothing);
    expect(find.byTooltip('Show favourites only'), findsNothing);

    await tap(tester, find.byType(StubeMediaTile));
    await settle(
      tester,
      done: () => find.bySemanticsLabel('Photo preview').evaluate().isNotEmpty,
    );
    expect(find.bySemanticsLabel('Photo preview'), findsOneWidget);
    expect(find.text('Remove from album'), findsNothing);

    await tap(tester, find.byTooltip('Back to album contents'));
    await tap(tester, find.byTooltip('Back to Albums'));
    expect(find.byTooltip('Edit album Hillside'), findsNothing);
    expect(changes(), isEmpty);
  });

  testWidgets('the_owner_stays_quieter_than_the_title', (tester) async {
    await openShared(tester);
    final owner = find.text('Shared by Alex · 1 item');
    final theme = Theme.of(tester.element(owner));
    final style = tester.widget<Text>(owner).style!;
    expect(style.color, theme.colorScheme.onSurfaceVariant);
    expect(style.fontSize, theme.textTheme.bodySmall!.fontSize);
  });

  Future<void> openPhoto(WidgetTester tester, {PhotosCopySaver? saver}) async {
    await openShared(
      tester,
      copies: PhotosSendCopyService(
        sharer: FakeSharer(),
        saver: saver,
        tempRoot: () async => locks,
        sweepsShareCache: false,
      ),
    );
    await tap(tester, find.byType(StubeMediaTile));
    await settle(
      tester,
      done: () => find.bySemanticsLabel('Photo preview').evaluate().isNotEmpty,
    );
  }

  final save = find.byTooltip('Save to phone');
  final agree = find.byKey(const ValueKey('photos-send-copy-confirm'));

  testWidgets('a_viewer_saves_a_photo_to_the_device', (tester) async {
    final saver = FakeSaver();
    await openPhoto(tester, saver: saver);
    await tap(tester, save);
    expect(home.requests.where(_isOriginal), isEmpty);

    await tester.ensureVisible(agree);
    await tester.tap(agree);
    await settleOrFail(
      tester,
      done: () => find
          .text(const EnglishSendCopyWords().saved(SavedMotion.none))
          .evaluate()
          .isNotEmpty,
      what: 'the photo to be saved',
    );
    expect(saver.saved.single.bytes, base64Decode(_png));
    expect(saver.saved.single.file.name, '2026-01-01_000000.png');
    expect(home.requests.where(_isOriginal), hasLength(1));
    expect(changes(), isEmpty);
  });

  testWidgets('a_photo_that_is_gone_is_not_saved', (tester) async {
    home.originalGone = true;
    final saver = FakeSaver();
    await openPhoto(tester, saver: saver);
    await tap(tester, save);
    await tester.ensureVisible(agree);
    await tester.tap(agree);
    await settleOrFail(
      tester,
      done: () =>
          find.textContaining('Nothing was saved').evaluate().isNotEmpty,
      what: 'the refusal',
    );
    expect(saver.saved, isEmpty);
  });

  testWidgets('saving_is_not_offered_where_the_device_cannot', (tester) async {
    await openPhoto(tester);
    expect(find.bySemanticsLabel('Photo preview'), findsOneWidget);
    expect(save, findsNothing);
  });

  Future<void> askToLeave(WidgetTester tester) async {
    await tap(tester, find.byTooltip('More actions'));
    await tap(tester, find.text('Leave album'));
  }

  testWidgets('back_keeps_the_album_when_asked_to_leave', (tester) async {
    await openShared(tester);
    await askToLeave(tester);
    expect(find.text('Leave'), findsOneWidget);

    await tester.binding.handlePopRoute();
    await settle(tester);
    expect(find.text('Leave'), findsNothing);
    expect(find.byTooltip('Back to Albums'), findsOneWidget);
  });

  testWidgets('back_waits_while_the_album_is_being_left', (tester) async {
    home.leaveGate = Completer<void>();
    await openShared(tester);
    await askToLeave(tester);
    await tester.tap(find.text('Leave'));
    await tester.pump();
    final running = find.byWidgetPredicate(
      (widget) => widget is StubeLoading && widget.label == 'Leaving the album',
    );
    expect(running, findsOneWidget);

    await tester.binding.handlePopRoute();
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pump();
    expect(running, findsOneWidget);

    home.leaveGate!.complete();
    await settle(tester);
    expect(find.text('Nothing shared with you yet'), findsOneWidget);
  });

  testWidgets('leaving_ends_the_share_that_names_the_person', (tester) async {
    await openShared(tester);
    await askToLeave(tester);
    expect(changes(), isEmpty);
    expect(
      find.text('Leave “Hillside”? You will no longer see it.'),
      findsOneWidget,
    );
    await tap(tester, find.text('Cancel'));
    expect(changes(), isEmpty);

    await askToLeave(tester);
    await tap(tester, find.text('Leave'));
    expect(changes(), ['DELETE /api/v1/shares/stube:core:share:${_id(_bea)}']);
    expect(find.text('Nothing shared with you yet'), findsOneWidget);
  });

  const leaveEveryone =
      'POST /api/v1/shares/stube:core:share:'
      '00000000-0000-7000-8000-0000000000ff/leave';

  testWidgets('an_album_for_everyone_can_be_left', (tester) async {
    home.subjects = [_everyone];
    await openShared(tester);
    await askToLeave(tester);
    expect(
      find.text('Leave “Hillside”? You will no longer see it.'),
      findsOneWidget,
    );
    expect(changes(), isEmpty);
    await tap(tester, find.text('Leave'));
    expect(changes(), [leaveEveryone]);
    expect(find.text('Hillside'), findsNothing);
  });

  testWidgets('leaving_ends_both_ways_the_album_reaches', (tester) async {
    home.subjects = [_bea, _everyone];
    await openShared(tester);
    await askToLeave(tester);
    await tap(tester, find.text('Leave'));
    expect(changes(), [
      leaveEveryone,
      'DELETE /api/v1/shares/stube:core:share:${_id(_bea)}',
    ]);
    expect(home.subjects, isEmpty);
    expect(find.text('Hillside'), findsNothing);
  });

  testWidgets('a_failed_leave_can_be_tried_again', (tester) async {
    home
      ..subjects = [_bea, _everyone]
      ..leaveFails = true;
    await openShared(tester);
    await askToLeave(tester);
    await tap(tester, find.text('Leave'));
    expect(find.text('Not now'), findsOneWidget);
    expect(home.subjects, [_bea, _everyone]);
    home.leaveFails = false;
    await tap(tester, find.text('Leave'));
    expect(home.subjects, isEmpty);
    expect(find.text('Hillside'), findsNothing);
  });

  testWidgets('an_older_server_says_the_album_cannot_be_left', (tester) async {
    home
      ..subjects = [_everyone]
      ..cannotLeave = true;
    await openShared(tester);
    await askToLeave(tester);
    await tap(tester, find.text('Leave'));
    expect(
      find.text(
        '“Hillside” is shared with everyone in the household, so you cannot '
        'leave it.',
      ),
      findsOneWidget,
    );
    expect(find.text('Leave'), findsNothing);
    expect(home.subjects, [_everyone]);
  });

  testWidgets('an_older_server_says_when_the_album_stays', (tester) async {
    home
      ..subjects = [_bea, _everyone]
      ..cannotLeave = true;
    await openShared(tester);
    await askToLeave(tester);
    await tap(tester, find.text('Leave'));
    expect(
      find.text(
        'Leave “Hillside”? It is also shared with everyone in the household, '
        'so you will still see it.',
      ),
      findsOneWidget,
    );
    expect(home.subjects, [_bea, _everyone]);
    await tap(tester, find.text('Leave'));
    expect(home.subjects, [_everyone]);
    expect(find.text('Hillside'), findsOneWidget);
  });

  testWidgets('a_left_behind_album_cannot_be_given_back', (tester) async {
    home
      ..subjects = [_everyone]
      ..ownerGone = true;
    await openShared(tester);
    await askToLeave(tester);
    expect(
      find.text(
        'Leave “Hillside”? You will no longer see it. Nobody can share it with '
        'you again, so this cannot be undone.',
      ),
      findsOneWidget,
    );
  });

  testWidgets('an_ended_share_leaves_the_list_on_the_way_back', (tester) async {
    await openShared(tester);
    home.subjects = [];
    await tap(tester, find.byTooltip('Refresh album contents'));
    expect(find.byType(StubeMediaTile), findsNothing);
    expect(find.byTooltip('More actions'), findsNothing);
    await tap(tester, find.byTooltip('Back to Albums'));
    expect(find.text('Hillside'), findsNothing);
  });

  testWidgets('a_link_opens_a_shared_album', (tester) async {
    await show(tester, link: _album);
    expect(find.text('Hillside'), findsOneWidget);
    expect(find.text('Shared by Alex · 1 item'), findsOneWidget);
    expect(find.byType(StubeMediaTile), findsOneWidget);

    await tap(tester, find.byTooltip('Back to Albums'));
    expect(find.text('Hillside'), findsOneWidget);
    expect(find.text('Mine'), findsNothing);
  });
}

bool _isOriginal(http.Request request) =>
    request.url.path.endsWith('/original');

String _id(String global) => global.split(':').last;
