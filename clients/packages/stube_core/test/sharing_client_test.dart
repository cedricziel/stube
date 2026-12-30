import 'dart:convert';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_api/stube_api.dart' show Audience, StubeClient;
import 'package:stube_core/stube_core.dart';
import 'package:test/test.dart';

const _folder = 'stube:files:folder:00000000-0000-4000-8000-000000000001';

const _linked = {
  'id': _folder,
  'type': 'files/folder',
  'title': 'x',
  'deep_link': '/files/folder/x',
  'icon': 'folder',
  'updated_at': '2029-01-01T00:00:00Z',
};

void main() {
  final seen = <http.Request>[];
  // Answers by path; a value that is a (status, body) pair is sent with that status.
  late Map<String, (int, Object?)> answers;

  SharingClient client() => SharingClient(
    StubeClient(
      baseUrl: Uri.parse('https://home.example.org'),
      bearerToken: () => 'tok',
      httpClient: MockClient((request) async {
        seen.add(request);
        final (status, body) =
            answers[request.url.path] ?? (404, {'status': 404});
        return http.Response(
          jsonEncode(body),
          status,
          headers: {
            'content-type': status >= 400
                ? 'application/problem+json'
                : 'application/json',
          },
        );
      }),
    ),
  );

  Map<String, Object?> page({List<Object?> items = const [], Object? next}) => {
    'items': items,
    'next_cursor': next,
  };

  setUp(() {
    seen.clear();
    answers = {
      '/api/v1/shares': (200, page()),
      '/api/v1/share-links': (200, page()),
    };
  });

  test('a_link_is_asked_for_made_listed_and_ended', () async {
    answers['/api/v1/authz/check'] = (200, {'allowed': true});
    answers['/api/v1/share-links'] = (
      200,
      {
        'id': 'l1',
        'object': _linked,
        'role': 'viewer',
        'has_password': true,
        'expires_at': '2030-01-01T00:00:00Z',
        'token': 't',
        'url': 'https://home.example.org/s/#t',
      },
    );
    expect(await client().mayShare(_folder), isTrue);
    expect(jsonDecode(seen.last.body), {
      'object': _folder,
      'permission': 'share',
    });

    final made = await client().createLink(
      _folder,
      expiresAt: '2030-01-01T00:00:00Z',
      password: 'pw',
    );
    expect(made, (id: 'l1', url: 'https://home.example.org/s/#t'));
    expect(jsonDecode(seen.last.body), {
      'object': _folder,
      'role': 'viewer',
      'expires_at': '2030-01-01T00:00:00Z',
      'password': 'pw',
    });

    answers['/api/v1/share-links'] = (
      200,
      page(
        items: [
          {
            'id': 'l1',
            'object': _linked,
            'role': 'viewer',
            'has_password': false,
            'expires_at': '2030-01-01T00:00:00Z',
            'created_at': '2029-01-01T00:00:00Z',
          },
        ],
      ),
    );
    expect(await client().myLinks(_folder), [
      (id: 'l1', expiresAt: '2030-01-01T00:00:00Z', hasPassword: false),
    ]);
    expect(seen.last.url.queryParameters['mine'], 'true');

    // A link that is gone already counts as ended: nothing answers for it here.
    await client().endLink('l1');
    expect(seen.last.method, 'DELETE');
    expect(seen.last.url.path, '/api/v1/share-links/l1');
  });

  test('the_links_to_photos_come_newest_first', () async {
    Map<String, Object?> link(String id, String type, String created) => {
      'id': id,
      'object': {..._linked, 'id': 'object-$id', 'type': type},
      'role': 'viewer',
      'has_password': id == 'new',
      'expires_at': '2030-01-01T00:00:00Z',
      'created_at': created,
    };
    answers['/api/v1/share-links'] = (
      200,
      page(
        items: [
          link('old', 'photos/asset', '2029-01-01T00:00:00Z'),
          link('file', 'files/file', '2029-03-01T00:00:00Z'),
          link('new', 'photos/asset', '2029-02-01T00:00:00Z'),
        ],
      ),
    );

    expect(await client().myPhotoLinks(), [
      (
        id: 'new',
        asset: 'object-new',
        expiresAt: '2030-01-01T00:00:00Z',
        hasPassword: true,
      ),
      (
        id: 'old',
        asset: 'object-old',
        expiresAt: '2030-01-01T00:00:00Z',
        hasPassword: false,
      ),
    ]);
    expect(seen.last.url.queryParameters['mine'], 'true');
    expect(seen.last.url.queryParameters, isNot(contains('object')));
  });

  test('an_object_without_shares_or_links_is_not_shared', () async {
    final sharing = await client().of(_folder);

    expect(sharing.shared, isFalse);
    expect(seen.map((r) => r.url.path), [
      '/api/v1/shares',
      '/api/v1/share-links',
    ]);
    for (final request in seen) {
      expect(request.url.queryParameters, {'object': _folder, 'limit': '1'});
    }
  });

  test('a_direct_share_is_shared', () async {
    answers['/api/v1/shares'] = (
      200,
      page(
        items: [
          {'id': 's1'},
        ],
      ),
    );

    final sharing = await client().of(_folder);

    expect(
      (sharing.grants, sharing.publicLinks, sharing.shared),
      (true, false, true),
    );
  });

  test('a_public_link_is_shared', () async {
    answers['/api/v1/share-links'] = (
      200,
      page(
        items: [
          {'id': 'l1'},
        ],
      ),
    );

    final sharing = await client().of(_folder);

    expect(
      (sharing.grants, sharing.publicLinks, sharing.shared),
      (false, true, true),
    );
  });

  test(
    'a_page_that_announces_another_page_is_shared_even_when_empty',
    () async {
      answers['/api/v1/shares'] = (200, page(next: 'c2'));

      expect((await client().of(_folder)).shared, isTrue);
    },
  );

  test('a_cursor_on_the_links_page_is_shared_even_when_empty', () async {
    answers['/api/v1/share-links'] = (200, page(next: 'c2'));

    final sharing = await client().of(_folder);

    expect((sharing.grants, sharing.publicLinks), (false, true));
  });

  test(
    'an_explicit_null_cursor_on_both_empty_pages_is_nothing_shared',
    () async {
      answers['/api/v1/shares'] = (
        200,
        {'items': <Object?>[], 'next_cursor': null},
      );
      answers['/api/v1/share-links'] = (
        200,
        {'items': <Object?>[], 'next_cursor': null},
      );

      final sharing = await client().of(_folder);

      expect((sharing.grants, sharing.publicLinks), (false, false));
    },
  );

  test('a_refusal_is_a_problem_and_no_answer', () async {
    answers['/api/v1/share-links'] = (
      403,
      {'type': 'urn:stube:problem:forbidden', 'title': 't', 'status': 403},
    );

    await expectLater(
      client().of(_folder),
      throwsA(isA<StubeProblem>().having((p) => p.status, 'status', 403)),
    );
  });

  group('is malformed when', () {
    final bad = <String, Object?>{
      'not_an_object': [1],
      'no_items': <String, Object?>{},
      'items_that_are_not_a_list': {'items': 'x'},
      'a_cursor_that_is_not_text': {'items': <Object?>[], 'next_cursor': 1},
      // The server always writes the key, null on the last page; an answer without it is
      // not a page the core wrote, so an empty list cannot be read as "nothing shared".
      'no_cursor_key_and_no_items': {'items': <Object?>[]},
      'no_cursor_key_with_an_item': {
        'items': [
          {'id': 's1'},
        ],
      },
      'a_number_cursor': {'items': <Object?>[], 'next_cursor': 0},
      'a_bool_cursor': {'items': <Object?>[], 'next_cursor': false},
      'a_list_cursor': {'items': <Object?>[], 'next_cursor': <Object?>[]},
      'a_map_cursor': {
        'items': <Object?>[],
        'next_cursor': <String, Object?>{},
      },
      'an_empty_cursor': {'items': <Object?>[], 'next_cursor': ''},
      'an_empty_cursor_with_an_item': {
        'items': [
          {'id': 's1'},
        ],
        'next_cursor': '',
      },
    };
    for (final path in ['/api/v1/shares', '/api/v1/share-links']) {
      bad.forEach((name, body) {
        test('$name at $path', () async {
          answers[path] = (200, body);

          await expectLater(
            client().of(_folder),
            throwsA(isA<SharingAnswerMalformed>()),
          );
        });
      });
    }
  });

  group('entries', () {
    test('lists_every_share_and_link_of_the_object_itself', () async {
      answers['/api/v1/shares'] = (
        200,
        page(
          items: [
            {
              'id': 's1',
              'subject': 'stube:identity:account:a',
              'role': 'viewer',
              'expires_at': '2030-01-01T00:00:00Z',
            },
          ],
        ),
      );
      answers['/api/v1/share-links'] = (
        200,
        page(
          items: [
            {
              'id': 'l1',
              'role': 'viewer',
              'has_password': false,
              'expires_at': '2027-01-01T00:00:00Z',
            },
          ],
        ),
      );

      final entries = await client().entries(_folder);

      expect(entries, hasLength(2));
      expect(entries.first, startsWith('share|s1|'));
      expect(entries.last, startsWith('link|l1|'));
      for (final request in seen) {
        expect(request.url.queryParameters['object'], _folder);
      }
    });

    test('a_change_in_who_or_what_it_allows_changes_the_line', () async {
      Future<String> line(String role, bool password) async {
        answers['/api/v1/share-links'] = (
          200,
          page(
            items: [
              {
                'id': 'l1',
                'role': role,
                'has_password': password,
                'expires_at': 'x',
              },
            ],
          ),
        );
        return (await client().entries(_folder)).single;
      }

      final base = await line('viewer', true);

      expect(await line('editor', true), isNot(base));
      expect(await line('viewer', false), isNot(base));
    });

    test('follows_the_cursor_to_the_last_page', () async {
      var calls = 0;
      final sharing = SharingClient(
        StubeClient(
          baseUrl: Uri.parse('https://home.example.org'),
          bearerToken: () => 'tok',
          httpClient: MockClient((request) async {
            final more = request.url.queryParameters['cursor'] == null;
            if (request.url.path == '/api/v1/shares') calls++;
            return http.Response(
              jsonEncode(
                request.url.path == '/api/v1/shares'
                    ? page(
                        items: [
                          {
                            'id': more ? 's1' : 's2',
                            'subject': 'x',
                            'role': 'viewer',
                          },
                        ],
                        next: more ? 'c2' : null,
                      )
                    : page(),
              ),
              200,
              headers: {'content-type': 'application/json'},
            );
          }),
        ),
      );

      final entries = await sharing.entries(_folder);

      expect(entries, hasLength(2));
      expect(calls, 2);
    });

    test('a_cursor_that_repeats_is_not_a_complete_answer', () async {
      answers['/api/v1/shares'] = (
        200,
        page(
          items: [
            {'id': 's1', 'subject': 'x', 'role': 'viewer'},
          ],
          next: 'same',
        ),
      );

      expect(client().entries(_folder), throwsA(isA<SharingAnswerMalformed>()));
    });

    test('an_item_without_an_id_is_malformed', () async {
      answers['/api/v1/shares'] = (
        200,
        page(
          items: [
            {'subject': 'x'},
          ],
        ),
      );

      expect(client().entries(_folder), throwsA(isA<SharingAnswerMalformed>()));
    });
  });

  group('what is shared with the account', () {
    Map<String, Object?> share(String id, String subject, String object) => {
      'id': id,
      'object': {
        'id': object,
        'type': 'photos/album',
        'title': 'Hillside',
        'icon': 'album',
        'updated_at': '2026-01-01T00:00:00Z',
        'deep_link': '/x',
      },
      'subject': subject,
      'role': 'viewer',
      'created_at': '2026-01-01T00:00:00Z',
    };

    test('own_shares_are_told_from_the_household_s', () async {
      answers['/api/v1/shares'] = (
        200,
        page(
          items: [
            share('s1', 'stube:core:account:me', _folder),
            share('s2', 'stube:core:household:home', _folder),
            share('s3', 'stube:core:account:me', 'stube:photos:album:other'),
          ],
        ),
      );

      final shares = await client().withMe(_folder);

      expect(shares.own, ['s1']);
      expect(shares.household, ['s2']);
      expect(seen.single.url.queryParameters['subject'], 'me');
      expect(seen.single.url.queryParameters, isNot(contains('object')));
    });

    test('leaving_a_household_share_names_it', () async {
      answers['/api/v1/shares/s2/leave'] = (204, '');

      await client().leave('s2');

      expect(seen.single.method, 'POST');
      expect(seen.single.url.path, '/api/v1/shares/s2/leave');
    });

    test('ending_a_share_that_is_gone_succeeds', () async {
      await client().end('s1');

      expect(seen.single.method, 'DELETE');
      expect(seen.single.url.path, '/api/v1/shares/s1');
    });

    test('a_refused_end_is_reported', () async {
      answers['/api/v1/shares/s1'] = (403, {'status': 403, 'title': 'No'});

      expect(client().end('s1'), throwsA(isA<StubeProblem>()));
    });
  });

  test('shares_names_everyone_an_object_is_shared_with', () async {
    answers['/api/v1/shares'] = (
      200,
      page(
        items: [
          for (final subject in [
            'stube:core:account:a',
            'stube:core:account:b',
          ])
            {
              'id': 'share-of-$subject',
              'object': {
                'id': _folder,
                'type': 'files/folder',
                'title': 'Folder',
                'icon': 'folder',
                'updated_at': '2026-01-01T00:00:00Z',
                'deep_link': '/files/x',
              },
              'subject': subject,
              'role': 'viewer',
              'created_at': '2026-01-01T00:00:00Z',
            },
        ],
      ),
    );

    expect(await client().shares(_folder), [
      (
        id: 'share-of-stube:core:account:a',
        subject: 'stube:core:account:a',
        role: 'viewer',
        expiresAt: null,
        audience: null,
        etag: null,
      ),
      (
        id: 'share-of-stube:core:account:b',
        subject: 'stube:core:account:b',
        role: 'viewer',
        expiresAt: null,
        audience: null,
        etag: null,
      ),
    ]);
    expect(seen.single.url.queryParameters['object'], _folder);
  });

  test('a_role_change_names_the_share_and_the_version_read', () async {
    answers['/api/v1/shares/s'] = (
      200,
      {
        'id': 's',
        'object': {
          'id': _folder,
          'type': 'files/folder',
          'title': 'Folder',
          'icon': 'folder',
          'updated_at': '2026-01-01T00:00:00Z',
          'deep_link': '/files/x',
        },
        'subject': 'stube:core:account:a',
        'role': 'contributor',
        'etag': '"v2"',
        'created_at': '2026-01-01T00:00:00Z',
      },
    );

    await client().changeRole('s', etag: '"v1"', role: 'contributor');

    final request = seen.single;
    expect((request.method, request.url.path), ('PATCH', '/api/v1/shares/s'));
    expect(request.headers['if-match'], '"v1"');
    expect(jsonDecode(request.body), {'role': 'contributor'});
  });

  test('a_household_share_leaves_guests_out', () async {
    for (final (subject, audience) in [
      ('stube:core:account:a', null),
      ('stube:core:household:h', 'members'),
    ]) {
      seen.clear();
      answers['/api/v1/shares'] = (403, {'title': 'Forbidden', 'status': 403});
      await expectLater(
        client().share(_folder, subject: subject, role: 'viewer'),
        throwsA(isA<Exception>()),
      );
      expect(seen.single.method, 'POST');
      expect(jsonDecode(seen.single.body), {
        'object': _folder,
        'subject': subject,
        'role': 'viewer',
        'audience': ?audience,
      });
    }
  });

  test('a_role_change_sends_the_role_with_the_expiry_and_audience', () async {
    answers['/api/v1/shares'] = (403, {'title': 'Forbidden', 'status': 403});
    await expectLater(
      client().share(
        _folder,
        subject: 'stube:core:household:h',
        role: 'contributor',
        expiresAt: '2027-01-01T00:00:00Z',
        audience: Audience.everyone,
      ),
      throwsA(isA<Exception>()),
    );
    expect(jsonDecode(seen.single.body), {
      'object': _folder,
      'subject': 'stube:core:household:h',
      'role': 'contributor',
      'expires_at': '2027-01-01T00:00:00Z',
      'audience': 'everyone',
    });
  });
}
