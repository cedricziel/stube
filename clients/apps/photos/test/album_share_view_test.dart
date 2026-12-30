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

import 'support/album_session.dart';
import 'support/app_fixture.dart';
import 'support/bundled_font.dart';

const _album = 'stube:photos:album:018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d6';
const _alex = 'stube:core:account:00000000-0000-7000-8000-00000000000a';
const _bea = 'stube:core:account:00000000-0000-7000-8000-00000000000b';
const _household = 'stube:core:household:00000000-0000-7000-8000-0000000000ff';
const _everyone = 'Everyone in the household';

/// A server whose album read names an audience, unless [offersAdding] is false.
class _Roles implements AlbumSharing {
  final list = <AlbumShare>[];
  Object? failure;
  Completer<void>? hold;
  final sent = <String>[];
  bool offersAdding = true;
  Completer<void>? holdAlbum;

  @override
  Future<SharedAlbumFacts> album(String album) async {
    await holdAlbum?.future;
    return (notShown: null, offersAdding: offersAdding);
  }

  @override
  Future<List<AlbumShare>> shares(String album) async => [...list];

  @override
  Future<void> share(
    String album, {
    required String subject,
    required AlbumRole role,
  }) async {
    sent.add('share $subject ${role.api}');
    list.add((
      id: 'share-${list.length}',
      subject: subject,
      role: role,
      etag: null,
    ));
  }

  @override
  Future<RoleChange> setRole(
    String album,
    AlbumShare share,
    AlbumRole role,
  ) async {
    sent.add('role ${share.id} ${role.api}');
    await hold?.future;
    if (failure case final error?) throw error;
    final at = list.indexWhere((other) => other.id == share.id);
    if (at < 0) return RoleChange.removed;
    list[at] = (id: share.id, subject: share.subject, role: role, etag: null);
    return RoleChange.done;
  }

  @override
  Future<void> end(String id) async => list.removeWhere((s) => s.id == id);
}

http.Response _json(Object body) => http.Response(
  jsonEncode(body),
  200,
  headers: {'content-type': 'application/json'},
);

/// The members and the album; [shares] answers the share list of the real client.
http.Client _server({
  List<Map<String, Object?>> shares = const [],
  String beaRole = 'member',
  Map<String, Object>? audience,
}) => MockClient((request) async {
  final path = request.url.path;
  if (request.method == 'DELETE') return http.Response('', 204);
  if (path == '/api/v1/shares') {
    return _json({'items': shares, 'next_cursor': null});
  }
  if (path == '/api/v1/household/members') {
    return _json({
      'items': [
        for (final (id, name, role) in [
          (_alex, 'Alex', 'owner'),
          (_bea, 'Bea', beaRole),
        ])
          {
            'id': id,
            'username': name.toLowerCase(),
            'display_name': name,
            'email': null,
            'role': role,
          },
      ],
      'next_cursor': null,
    });
  }
  return _json({
    'description': '',
    'id': _album,
    'owner': _alex,
    'role': 'owner',
    'title': 'Hillside',
    'revision': 1,
    'sort': 'taken_desc',
    'created_at': '2026-01-01T00:00:00Z',
    'updated_at': '2026-01-01T00:00:00Z',
    'audience': ?audience,
  });
});

/// A server that changes a share by its id and version, with one share of Bea's.
class _Versioned {
  final requests = <http.Request>[];

  /// What a `PATCH` answers instead of changing the share.
  int? refuses;

  /// The role the share has by then, when a `PATCH` is refused.
  String roleByThen = 'viewer';

  String? role = 'viewer';
  int version = 1;

  Map<String, Object?> get share => {
    'id': 'b',
    'etag': '"v$version"',
    'object': {
      'id': _album,
      'type': 'photos/album',
      'title': 'Hillside',
      'icon': 'album',
      'updated_at': '2026-01-01T00:00:00Z',
      'deep_link': '/photos/albums/x',
    },
    'subject': _bea,
    'role': role,
    'created_at': '2026-01-01T00:00:00Z',
  };

  late final http.Client client = MockClient((request) async {
    final path = request.url.path;
    if (path.startsWith('/api/v1/shares') && request.method != 'GET') {
      requests.add(request);
      if (refuses case final status?) {
        version++;
        role = status == 404 ? null : roleByThen;
        return http.Response(
          jsonEncode({
            'type': status == 404
                ? 'urn:stube:problem:not-found'
                : 'urn:stube:problem:precondition-failed',
            'title': 'problem',
            'status': status,
          }),
          status,
          headers: {'content-type': 'application/problem+json'},
        );
      }
      role = (jsonDecode(request.body) as Map)['role'] as String;
      version++;
      return _json(share);
    }
    if (path == '/api/v1/shares') {
      return _json({
        'items': [if (role != null) share],
        'next_cursor': null,
      });
    }
    final base = _server(audience: {'everyone': false, 'accounts': <String>[]});
    return http.Response.fromStream(
      await base.send(http.Request(request.method, request.url)),
    );
  });
}

void main() {
  late Directory locks;
  late _Roles roles;

  setUp(() async {
    locks = await Directory.systemTemp.createTemp('album-share-view');
    roles = _Roles();
  });

  tearDown(() => locks.delete(recursive: true));

  Future<void> open(
    WidgetTester tester, {
    AlbumSharing? sharing,
    http.Client? client,
    Future<bool> Function(String album)? filledByBackup,
  }) async {
    final session = await albumSession(
      tester,
      accountId: _alex,
      locks: locks,
      household: _household,
    );
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: Scaffold(
          body: AlbumShareView(
            album: PhotosAlbumSummary.fromJson(const {
              'count': 3,
              'description': '',
              'id': _album,
              'owner': _alex,
              'role': 'owner',
              'shared': true,
              'title': 'Hillside',
              'updated_at': '2026-01-01T00:00:00Z',
            }),
            session: session,
            httpClient: client ?? _server(),
            isSessionActive: (_) => true,
            onAuthenticationFailure: (_) async {},
            onRetryAfter: (_) {},
            onChanged: () {},
            onBack: () {},
            fillsPage: true,
            sharing: sharing,
            filledByBackup: filledByBackup,
          ),
        ),
      ),
    );
    await settle(tester);
  }

  Future<void> tap(WidgetTester tester, Finder target) async {
    await tester.ensureVisible(target);
    await tester.pumpAndSettle();
    await tester.tap(target);
    await tester.pump();
    await settle(tester);
  }

  Finder role(String name, AlbumRole current) =>
      find.bySemanticsLabel('Access for $name: ${current.label}');

  Future<void> choose(
    WidgetTester tester,
    String name,
    AlbumRole from,
    AlbumRole to,
  ) async {
    await tap(tester, role(name, from));
    await tap(tester, find.widgetWithText(ListTile, to.label).last);
  }

  for (final (kind, name, subject) in [
    ('person', 'Bea', _bea),
    ('household', _everyone, _household),
  ]) {
    testWidgets('backup_before_sharing_with_$kind', (tester) async {
      final pending = Completer<bool>();
      final warning = find.textContaining('Backup adds new photos');
      final share = find.bySemanticsLabel('Share: $name');
      await open(tester, sharing: roles, filledByBackup: (_) => pending.future);

      expect(find.text('Not shared with anyone at home'), findsOneWidget);
      expect(warning, findsNothing);
      if (share.evaluate().isNotEmpty) await tap(tester, share);
      expect(roles.sent, isEmpty);
      expect(share, findsNothing);

      pending.complete(true);
      await settle(tester);
      expect(warning, findsOneWidget);
      expect(
        tester.getTopLeft(warning).dy,
        lessThan(tester.getTopLeft(share).dy),
      );
      await tap(tester, share);
      expect(roles.sent, ['share $subject viewer']);
    });
  }

  testWidgets('removal_stays_available_while_checking_backup', (tester) async {
    final pending = Completer<bool>();
    roles.list.add((id: 'b', subject: _bea, role: AlbumRole.view, etag: null));
    await open(tester, sharing: roles, filledByBackup: (_) => pending.future);

    expect(find.textContaining('If a phone'), findsNothing);
    await tap(tester, find.bySemanticsLabel('Remove: Bea'));
    expect(find.text('Stop sharing with Bea?'), findsOneWidget);
    expect(roles.list.single.subject, _bea);
    await tap(tester, find.widgetWithText(FilledButton, 'Stop sharing'));
    expect(roles.list, isEmpty);
    expect(find.bySemanticsLabel('Share: Bea'), findsNothing);
    pending.complete(false);
    await settle(tester);
    expect(find.bySemanticsLabel('Share: Bea'), findsOneWidget);
  });

  testWidgets('backup_check_failure_allows_removal_and_retry', (tester) async {
    roles.list.add((id: 'b', subject: _bea, role: AlbumRole.view, etag: null));
    var attempts = 0;
    await open(
      tester,
      sharing: roles,
      filledByBackup: (_) async {
        if (++attempts == 1) throw const FileSystemException();
        return false;
      },
    );

    expect(
      find.textContaining('Could not check whether backup'),
      findsOneWidget,
    );
    expect(find.bySemanticsLabel('Share: $_everyone'), findsNothing);
    expect(find.textContaining('If a phone'), findsNothing);
    await tap(tester, find.bySemanticsLabel('Remove: Bea'));
    expect(find.text('Stop sharing with Bea?'), findsOneWidget);
    expect(roles.list.single.subject, _bea);
    await tap(tester, find.widgetWithText(FilledButton, 'Stop sharing'));
    expect(roles.list, isEmpty);
    expect(find.bySemanticsLabel('Share: Bea'), findsNothing);
    await tap(tester, find.text('Retry backup check'));
    expect(find.bySemanticsLabel('Share: Bea'), findsOneWidget);
    expect(find.textContaining('Could not check whether backup'), findsNothing);
  });

  testWidgets('says_that_backup_shares_new_photos_by_itself', (tester) async {
    final asked = <String>[];
    await open(
      tester,
      sharing: roles,
      filledByBackup: (album) async {
        asked.add(album);
        return true;
      },
    );
    expect(asked, [_album]);
    expect(find.textContaining('If a phone'), findsNothing);
    final notice = find.text(
      'Backup adds new photos and videos from your phone or tablet’s album to this album. '
      'Everyone it is shared with sees them, with the location they carry.',
    );
    expect(notice, findsOneWidget);
    expect(
      tester.getTopLeft(notice).dy,
      lessThan(tester.getTopLeft(find.text('Share with')).dy),
    );
  });

  testWidgets('says it also when the people could not be read', (tester) async {
    await open(
      tester,
      client: MockClient((_) async => http.Response('', 500)),
      filledByBackup: (_) async => true,
    );
    expect(find.text('Retry'), findsOneWidget);
    expect(find.textContaining('Backup adds new photos'), findsOneWidget);
  });

  testWidgets('says_only_what_may_happen_for_another_album', (tester) async {
    await open(tester, sharing: roles, filledByBackup: (_) async => false);
    expect(find.textContaining('Backup adds'), findsNothing);
    expect(
      find.text(
        'If a phone or tablet’s backup fills this album, new photos and videos are added and shared '
        'too, with their location.',
      ),
      findsOneWidget,
    );
  });

  testWidgets('says_what_may_happen_where_the_app_cannot_know', (tester) async {
    await open(tester, sharing: roles);
    expect(
      find.text(
        'If a phone or tablet’s backup fills this album, new photos and videos are added and shared '
        'too, with their location.',
      ),
      findsOneWidget,
    );
  });

  testWidgets('stop_sharing_asks_first', (tester) async {
    roles.list.add((id: 'b', subject: _bea, role: AlbumRole.view, etag: null));
    await open(tester, sharing: roles);
    final question = find.text(
      'They lose the album, and the others no longer see what they added. '
      'Copies they saved stay with them.',
    );

    await tap(tester, find.widgetWithText(TextButton, 'Remove'));
    expect(find.text('Stop sharing with Bea?'), findsOneWidget);
    expect(question, findsOneWidget);
    await tap(tester, find.widgetWithText(TextButton, 'Cancel'));
    expect(roles.list, hasLength(1));
    expect(question, findsNothing);

    await tap(tester, find.widgetWithText(TextButton, 'Remove'));
    await tap(tester, find.widgetWithText(FilledButton, 'Stop sharing'));
    expect(roles.list, isEmpty);
  });

  testWidgets('somebody_the_household_still_covers_is_not_said_to_lose_it', (
    tester,
  ) async {
    roles.list.addAll([
      (id: 'b', subject: _bea, role: AlbumRole.add, etag: null),
      (id: 'h', subject: _household, role: AlbumRole.view, etag: null),
    ]);
    await open(tester, sharing: roles);

    await tap(tester, find.widgetWithText(TextButton, 'Remove').first);
    expect(
      find.text(
        'They can still see the album through “$_everyone”. They can no '
        'longer add to it.',
      ),
      findsOneWidget,
    );
    await tap(tester, find.widgetWithText(TextButton, 'Cancel'));

    await tap(tester, find.widgetWithText(TextButton, 'Remove').last);
    expect(
      find.textContaining('People you chose by name keep the album.'),
      findsOneWidget,
    );
  });

  testWidgets('changes_who_may_add', (tester) async {
    await open(tester, sharing: roles);
    expect(role('Bea', AlbumRole.view), findsOneWidget);
    expect(role(_everyone, AlbumRole.view), findsOneWidget);
    await choose(tester, 'Bea', AlbumRole.view, AlbumRole.add);
    expect(roles.sent, isEmpty);
    await tap(tester, find.bySemanticsLabel('Share: Bea'));
    expect(roles.sent, ['share $_bea contributor']);
    expect(role('Bea', AlbumRole.add), findsOneWidget);

    await choose(tester, 'Bea', AlbumRole.add, AlbumRole.view);
    expect(roles.sent.last, 'role share-0 viewer');
    expect(role('Bea', AlbumRole.view), findsOneWidget);
    expect(find.text('Bea is set to “Can view”.'), findsOneWidget);

    roles.hold = Completer<void>();
    await choose(tester, 'Bea', AlbumRole.view, AlbumRole.add);
    expect(find.text('Changing access for Bea'), findsOneWidget);
    expect(role('Bea', AlbumRole.view), findsOneWidget);
    expect(
      tester
          .widget<TextButton>(find.widgetWithText(TextButton, 'Remove'))
          .onPressed,
      isNull,
    );
    roles.failure = const SocketException('offline');
    roles.hold!.complete();
    await settle(tester);
    expect(
      find.text('The access for Bea could not be changed. Try again.'),
      findsOneWidget,
    );
    expect(find.text('Changing access for Bea'), findsNothing);
    expect(role('Bea', AlbumRole.view), findsOneWidget);
    expect(
      tester.getTopLeft(find.textContaining('could not be changed')).dy,
      greaterThan(tester.getTopLeft(find.text('Who can see it')).dy),
    );

    final before = roles.sent.length;
    await choose(tester, 'Bea', AlbumRole.view, AlbumRole.view);
    expect(roles.sent, hasLength(before));
  });

  testWidgets('says_when_the_household_gives_more', (tester) async {
    const note = 'Can view and add through “Everyone in the household”';
    roles.list.addAll([
      (id: 'h', subject: _household, role: AlbumRole.add, etag: null),
      (id: 'b', subject: _bea, role: AlbumRole.view, etag: null),
    ]);
    await open(tester, sharing: roles);
    // In Bea's row: below her name, above the next one.
    final top = tester.getTopLeft(find.text(note)).dy;
    expect(top, greaterThan(tester.getTopLeft(find.text('Bea')).dy));
    expect(top, lessThan(tester.getTopLeft(find.text(_everyone)).dy));
    expect(
      tester.getTopLeft(find.text('Bea')).dy,
      lessThan(tester.getTopLeft(find.text(_everyone)).dy),
    );
    expect(find.text('Share with'), findsNothing);

    await choose(tester, _everyone, AlbumRole.add, AlbumRole.view);
    expect(find.text(note), findsNothing);
  });

  for (final (beaRole, notice) in [
    ('member', 'Bea can still see this album through “$_everyone”.'),
    ('guest', 'The album is no longer shared with Bea.'),
  ]) {
    testWidgets('removing_a_share_of_a_${beaRole}_says_what_is_left', (
      tester,
    ) async {
      roles
        ..offersAdding = false
        ..list.addAll([
          (id: 'h', subject: _household, role: AlbumRole.view, etag: null),
          (id: 'b', subject: _bea, role: AlbumRole.view, etag: null),
        ]);
      await open(
        tester,
        sharing: roles,
        client: _server(beaRole: beaRole),
      );
      await tap(tester, find.bySemanticsLabel('Remove: Bea'));
      await tap(tester, find.widgetWithText(FilledButton, 'Stop sharing'));
      expect(find.text(notice), findsOneWidget);
    });
  }

  for (final (covered, notice) in [
    (false, 'Access for Bea was removed meanwhile, so it was not changed.'),
    (
      true,
      'Access for Bea was removed meanwhile, so it was not changed. '
          'Bea can still see this album through “$_everyone”.',
    ),
  ]) {
    testWidgets('a_role_change_for_an_ended_share_covered_$covered', (
      tester,
    ) async {
      roles.list.addAll([
        if (covered)
          (id: 'h', subject: _household, role: AlbumRole.view, etag: null),
        (id: 'b', subject: _bea, role: AlbumRole.view, etag: null),
      ]);
      await open(tester, sharing: roles);
      roles.list.removeWhere((share) => share.id == 'b');
      await choose(tester, 'Bea', AlbumRole.view, AlbumRole.add);
      expect(find.text(notice), findsOneWidget);
      expect(find.textContaining('Try again'), findsNothing);
      expect(find.bySemanticsLabel('Remove: Bea'), findsNothing);
    });
  }

  testWidgets('a_person_can_add_while_everyone_only_views', (tester) async {
    roles.list.add((
      id: 'h',
      subject: _household,
      role: AlbumRole.view,
      etag: null,
    ));
    await open(tester, sharing: roles);
    await choose(tester, 'Bea', AlbumRole.view, AlbumRole.add);
    await tap(tester, find.bySemanticsLabel('Share: Bea'));
    expect(roles.sent, ['share $_bea contributor']);
  });

  testWidgets('no_audience_in_the_album_read_offers_no_roles', (tester) async {
    roles
      ..offersAdding = false
      ..list.addAll([
        (id: 'h', subject: _household, role: AlbumRole.add, etag: null),
        (id: 'b', subject: _bea, role: AlbumRole.view, etag: null),
      ]);
    await open(tester, sharing: roles);
    expect(find.textContaining('Can view'), findsNothing);
    expect(find.textContaining('cannot add, change'), findsOneWidget);
    expect(find.text('Share with'), findsNothing);
  });

  testWidgets('says_nothing_about_adding_until_the_server_answers', (
    tester,
  ) async {
    final answer = Completer<void>();
    roles.holdAlbum = answer;
    await open(tester, sharing: roles);
    expect(find.textContaining('People you share with'), findsNothing);
    answer.complete();
    await settle(tester);
    expect(find.textContaining('Can view and add'), findsOneWidget);
  });

  testWidgets('an_audience_from_the_server_offers_roles', (tester) async {
    await open(
      tester,
      client: _server(audience: {'everyone': false, 'accounts': <String>[]}),
    );
    expect(find.textContaining('Can view'), findsWidgets);
    expect(find.textContaining('cannot add, change'), findsNothing);
  });

  testWidgets('a_role_change_names_the_version_it_read', (tester) async {
    final server = _Versioned();
    await open(tester, client: server.client);
    await choose(tester, 'Bea', AlbumRole.view, AlbumRole.add);
    await choose(tester, 'Bea', AlbumRole.add, AlbumRole.view);
    expect(
      [
        for (final request in server.requests)
          (
            request.method,
            request.url.path,
            request.headers['if-match'],
            jsonDecode(request.body),
          ).toString(),
      ],
      [
        (
          'PATCH',
          '/api/v1/shares/b',
          '"v1"',
          {'role': 'contributor'},
        ).toString(),
        ('PATCH', '/api/v1/shares/b', '"v2"', {'role': 'viewer'}).toString(),
      ],
    );
    expect(find.text('Bea is set to “Can view”.'), findsOneWidget);
  });

  testWidgets('a_role_change_for_a_removed_share_brings_nothing_back', (
    tester,
  ) async {
    final server = _Versioned()..refuses = 404;
    await open(tester, client: server.client);
    await choose(tester, 'Bea', AlbumRole.view, AlbumRole.add);
    expect(server.requests.map((r) => r.method), ['PATCH']);
    expect(
      find.text('Access for Bea was removed meanwhile, so it was not changed.'),
      findsOneWidget,
    );
    expect(find.bySemanticsLabel('Remove: Bea'), findsNothing);
  });

  testWidgets('a_role_change_over_another_asks_to_choose_again', (
    tester,
  ) async {
    final server = _Versioned()
      ..refuses = 412
      ..roleByThen = 'contributor';
    await open(tester, client: server.client);
    await choose(tester, 'Bea', AlbumRole.view, AlbumRole.add);
    expect(server.requests.map((r) => r.method), ['PATCH']);
    expect(
      find.text(
        'Access for Bea was changed meanwhile. Check it and choose again.',
      ),
      findsOneWidget,
    );
    expect(role('Bea', AlbumRole.add), findsOneWidget);

    server.refuses = null;
    await choose(tester, 'Bea', AlbumRole.add, AlbumRole.view);
    expect(server.requests.last.headers['if-match'], '"v2"');
  });

  testWidgets('without_roles_the_screen_is_as_today', (tester) async {
    Map<String, Object?> share(String id, String subject, String role) => {
      'id': id,
      'object': {
        'id': _album,
        'type': 'photos/album',
        'title': 'Hillside',
        'icon': 'album',
        'updated_at': '2026-01-01T00:00:00Z',
        'deep_link': '/photos/albums/x',
      },
      'subject': subject,
      'role': role,
      'created_at': '2026-01-01T00:00:00Z',
    };
    await open(
      tester,
      client: _server(
        shares: [
          share('b', _bea, 'contributor'),
          share('h', _household, 'viewer'),
        ],
      ),
    );
    expect(find.textContaining('Can view'), findsNothing);
    expect(find.textContaining('cannot add, change'), findsOneWidget);
    expect(find.text('Share with'), findsNothing);
    expect(find.bySemanticsLabel('Remove: Bea'), findsOneWidget);
  });

  testWidgets('people_come_before_the_explanations_at_large_text', (
    tester,
  ) async {
    await tester.runAsync(loadBundledFont);
    tester.view.physicalSize = const Size(320, 640);
    tester.view.devicePixelRatio = 1;
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    await open(tester, sharing: roles);

    final people = find.text('Who can see it');
    expect(tester.getBottomLeft(people).dy, lessThan(640));
    final intro = find.textContaining('People you share with');
    await tester.ensureVisible(intro);
    final share = find.bySemanticsLabel('Share: Bea');
    expect(
      tester.getTopLeft(intro).dy,
      greaterThan(tester.getTopLeft(share).dy),
    );
    final backup = find.textContaining('backup fills this album');
    expect(
      tester.getTopLeft(backup).dy,
      lessThan(tester.getTopLeft(people).dy),
      reason: 'what may be shared is said before the Share buttons',
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('roles_fit_a_small_phone_with_large_text', (tester) async {
    tester.view.physicalSize = const Size(320, 640);
    tester.view.devicePixelRatio = 1;
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
    roles.list.addAll([
      (id: 'h', subject: _household, role: AlbumRole.add, etag: null),
      (id: 'b', subject: _bea, role: AlbumRole.view, etag: null),
    ]);
    await open(tester, sharing: roles);
    for (final (name, current) in [
      ('Bea', AlbumRole.view),
      (_everyone, AlbumRole.add),
    ]) {
      final button = find.ancestor(
        of: role(name, current),
        matching: find.byType(OutlinedButton),
      );
      await tester.ensureVisible(button);
      expect(tester.getSize(button).height, greaterThanOrEqualTo(48));
    }
    await tap(tester, role('Bea', AlbumRole.view));
    expect(tester.takeException(), isNull);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    expect(find.text('Access for Bea'), findsNothing);
  });

  testWidgets('a_role_change_keeps_expiry_and_audience_and_revives_nothing', (
    tester,
  ) async {
    final session = await albumSession(
      tester,
      accountId: _alex,
      locks: locks,
      household: _household,
    );
    final posted = <Object?>[];
    final live = <Map<String, Object?>>[
      {
        'id': 'h',
        'object': {
          'id': _album,
          'type': 'photos/album',
          'title': 'Hillside',
          'icon': 'album',
          'updated_at': '2026-01-01T00:00:00Z',
          'deep_link': '/photos/albums/x',
        },
        'subject': _household,
        'role': 'viewer',
        'audience': 'everyone',
        'expires_at': '2027-01-01T00:00:00Z',
        'created_at': '2026-01-01T00:00:00Z',
      },
    ];
    final httpClient = MockClient((request) async {
      if (request.method == 'GET') {
        return _json({'items': live, 'next_cursor': null});
      }
      posted.add(jsonDecode(request.body));
      return http.Response('', 403);
    });
    final sharing = CoreAlbumSharing(
      SharingClient.forSession(
        session,
        httpClient: httpClient,
        isCurrent: () => true,
        onAuthenticationFailure: (_) async {},
      ),
      OwnerAlbumContentsClient(
        session: session,
        httpClient: httpClient,
        isCurrent: () => true,
        onAuthenticationFailure: (_) async {},
      ),
    );
    const share = (
      id: 'h',
      subject: _household,
      role: AlbumRole.view,
      etag: null,
    );

    Future<Object?> change() => tester.runAsync<Object?>(() async {
      try {
        return await sharing.setRole(_album, share, AlbumRole.add);
      } catch (error) {
        return error;
      }
    });

    expect(await change(), isNotNull);
    expect(posted.single, {
      'object': _album,
      'subject': _household,
      'role': 'contributor',
      'audience': 'everyone',
      'expires_at': '2027-01-01T00:00:00Z',
    });

    live.clear();
    expect(await change(), RoleChange.removed);
    expect(posted, hasLength(1));
  });
}
