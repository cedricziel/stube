// The import names who sees a shared album, wherever its audience warning is shown.

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:photos/import/album_guard.dart';
import 'package:photos/import/album_picker.dart';
import 'package:photos/import/destination_rules.dart';
import 'package:photos/texts/share_words.dart';
import 'package:photos/texts/share_words_de.dart';
import 'package:stube_ui/stube_ui.dart';

import 'albums_adapter_support.dart';

const _bea = 'stube:core:account:b';
const _sam = 'stube:core:account:s';
const _household = 'stube:core:household:h';

final class _Albums implements AlbumList, AlbumAudiences {
  _Albums(this.listed);

  final List<AlbumListing> listed;
  final names = Completer<AlbumViewers?>();
  final asked = <String>[];

  @override
  Future<List<AlbumListing>> list() async => listed;

  @override
  Future<AlbumViewers?> audience(String albumId) {
    asked.add(albumId);
    return names.future;
  }
}

void main() {
  group('the names', () {
    late AlbumWorld w;

    setUp(() async => w = await AlbumWorld.open());
    tearDown(() async => w.close());

    void sharedWith(List<String> subjects, {int members = 200}) {
      w.wire.answer = (request, _) => switch (request.url.path) {
        '/api/v1/shares' => jsonOf({
          'items': [
            for (final subject in subjects)
              {
                'id': 'share-$subject',
                'object': {
                  'id': albumGlobal,
                  'type': 'photos/album',
                  'title': 'Holiday',
                  'icon': 'album',
                  'updated_at': '2026-01-01T00:00:00Z',
                  'deep_link': '/photos/albums/x',
                },
                'subject': subject,
                'role': 'viewer',
                'created_at': '2026-01-01T00:00:00Z',
              },
          ],
          'next_cursor': null,
        }),
        '/api/v1/household/members' when members == 200 => jsonOf({
          'items': [
            {
              'id': _sam,
              'username': 'sam',
              'display_name': 'Sam',
              'email': null,
              'role': 'member',
            },
            {
              'id': _bea,
              'username': 'bea',
              'display_name': 'Bea',
              'email': null,
              'role': 'member',
            },
          ],
        }),
        _ => http.Response('{}', members),
      };
    }

    for (final (subjects, words, german) in [
      ([_bea], 'Bea', 'Bea geteilt'),
      ([_sam, _bea], 'Bea and Sam', 'Bea und Sam geteilt'),
      (
        [_sam, _bea, 'stube:core:account:x'],
        'Bea, Sam and one other person',
        'Bea, Sam und einer weiteren Person geteilt',
      ),
      (
        ['stube:core:account:x', 'stube:core:account:y'],
        '2 people',
        '2 Personen geteilt',
      ),
      (
        [_bea, _household],
        'everyone in the household, including people who join later',
        'allen im Haushalt geteilt, auch mit Personen, die später dazukommen',
      ),
    ]) {
      test('are "$words" for ${subjects.length} shares', () async {
        sharedWith(subjects);
        final viewers = (await w.albums().audience(albumGlobal))!;
        expect(
          const EnglishShareWords().audienceNamed(viewers, theirs: false),
          startsWith('This album is shared with $words. '),
        );
        expect(
          const GermanShareWords().audienceNamed(viewers, theirs: false),
          startsWith('Dieses Album ist mit $german. '),
        );
        expect(w.wire.seen.first.url.queryParameters['object'], albumGlobal);
      });
    }

    test('of an album shared with the person come from the album', () async {
      const owner = 'stube:core:account:o';
      w.wire.pages = {
        null: {
          'items': [albumJson(albumGlobal, role: 'contributor', shared: true)],
          'next_cursor': null,
        },
      };
      w.wire.answer = (request, _) => switch (request.url.path) {
        '/api/photos/v1/albums/$albumUuid' => jsonOf({
          ...albumJson(albumGlobal, role: 'contributor', shared: true),
          'owner': owner,
          'revision': 1,
          'sort': 'taken_desc',
          'created_at': '2026-01-01T00:00:00Z',
          'audience': {
            'everyone': false,
            'accounts': [owner, _bea],
          },
        }),
        '/api/v1/household/members' => jsonOf({
          'items': [
            {
              'id': owner,
              'username': 'ola',
              'display_name': 'Ola',
              'email': null,
              'role': 'member',
            },
            {
              'id': _bea,
              'username': 'bea',
              'display_name': 'Bea',
              'email': null,
              'role': 'member',
            },
          ],
        }),
        _ => null,
      };
      final albums = w.albums();
      await albums.list();

      expect((await albums.audience(albumGlobal))!.names, ['Bea', 'Ola']);
      expect(
        w.wire.seen.map((r) => r.url.path),
        isNot(contains('/api/v1/shares')),
      );
    });

    test('are unknown, not private, when no share is listed', () async {
      sharedWith([]);
      expect(await w.albums().audience(albumGlobal), isNull);
    });

    test('are unknown when the household cannot be read', () async {
      sharedWith([_bea], members: 500);
      expect(await w.albums().audience(albumGlobal), isNull);
    });
  });

  group('the warning', () {
    const shared = AlbumListing(id: 'a', role: 'owner', shared: true);
    const plain = AlbumListing(id: 'b', role: 'owner');
    const theirs = AlbumListing(
      id: 'c',
      role: 'contributor',
      shared: true,
      name: 'Theirs',
    );

    Future<_Albums> show(WidgetTester tester, String id) async {
      final albums = _Albums(const [shared, plain, theirs]);
      final offer = await DestinationOffer.read(albums);
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          home: Scaffold(
            body: AlbumPicker(
              offer: offer,
              broken: false,
              destination: offer.choose(id)!,
              acknowledged: false,
              onChoose: (_) {},
              onAcknowledged: (_) {},
            ),
          ),
        ),
      );
      return albums;
    }

    testWidgets('names_who_sees_a_shared_album', (tester) async {
      final albums = await show(tester, 'a');
      expect(find.textContaining('This album is shared.'), findsOneWidget);

      albums.names.complete(const AlbumViewers(['Bea', 'Sam']));
      await tester.pump();
      expect(
        find.textContaining('This album is shared with Bea and Sam.'),
        findsOneWidget,
      );
      expect(find.textContaining('with their location'), findsOneWidget);
    });

    testWidgets('stays_when_the_names_are_unknown', (tester) async {
      final albums = await show(tester, 'a');
      albums.names.complete(null);
      await tester.pump();
      expect(find.textContaining('This album is shared.'), findsOneWidget);
    });

    testWidgets('names_who_sees_an_album_shared_with_the_person', (
      tester,
    ) async {
      final albums = await show(tester, 'c');
      expect(find.text('Shared with you'), findsOneWidget);
      expect(
        find.textContaining('Its owner can share it with more people later.'),
        findsOneWidget,
      );

      albums.names.complete(const AlbumViewers(['Bea', 'Ola']));
      await tester.pump();
      expect(
        find.textContaining('This album is shared with Bea and Ola.'),
        findsOneWidget,
      );
      expect(find.textContaining('with their location'), findsOneWidget);
      expect(
        find.textContaining('Its owner can share it with more people later.'),
        findsOneWidget,
      );
    });

    testWidgets('asks_nothing_for_an_album_not_listed_as_shared', (
      tester,
    ) async {
      final albums = await show(tester, 'b');
      expect(albums.asked, isEmpty);
      expect(find.textContaining("can't check who can see"), findsOneWidget);
    });
  });
}
