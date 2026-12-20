import 'dart:convert';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_api/stube_api.dart' show StubeClient;
import 'package:stube_core/stube_core.dart';
import 'package:test/test.dart';

const _folder = 'stube:files:folder:00000000-0000-4000-8000-000000000001';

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
}
