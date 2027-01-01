import 'dart:convert';
import 'dart:io';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_core/stube_core.dart';
import 'package:test/test.dart';

const _notice = 'stube:core:notification:01a26f42-61de-7532-a567-24ef9be60001';

http.Response _json(Object body, [int status = 200]) => http.Response(
  jsonEncode(body),
  status,
  headers: {
    'content-type': status < 400
        ? 'application/json'
        : 'application/problem+json',
  },
);

void main() {
  late Directory temp;
  late AccountSession session;

  setUp(() async {
    temp = await Directory.systemTemp.createTemp('notifications');
    final server = Server(
      origin: Uri.parse('https://home.example.test'),
      info: ServerInfo(name: 'Home', version: '1', modules: const {}),
    );
    final tokens = TokenManager.forAccount(
      secrets: _Store(),
      accountId: 'stube:identity:account:alex',
      server: server.origin,
      tokenEndpoint: Uri.parse('https://home.example.test/token'),
      clientId: 'stube-app',
      lockDirectory: temp,
      httpClient: MockClient((_) async => http.Response('{}', 500)),
    );
    await tokens.adopt(
      TokenSet(
        accessToken: 'active-token',
        refreshToken: 'refresh-token',
        expiresAt: DateTime.now().add(const Duration(hours: 1)),
        scopes: const ['openid'],
      ),
      const SignedInAccount(
        subject: 'stube:identity:account:alex',
        sessionId: 'session-1',
      ),
      server: server.origin,
    );
    session = AccountSession(
      record: AccountRecord(
        server: server.origin,
        accountId: 'stube:identity:account:alex',
      ),
      server: server,
      tokens: tokens,
    );
  });

  tearDown(() => temp.delete(recursive: true));

  late List<http.Request> requests;
  var current = true;

  setUp(() {
    requests = [];
    current = true;
  });

  NotificationsClient client(
    http.Response Function(http.Request) answer, {
    String Function()? language,
  }) => NotificationsClient(
    session: session,
    language: language,
    httpClient: MockClient((request) async {
      requests.add(request);
      return answer(request);
    }),
    isCurrent: () => current,
    onAuthenticationFailure: (_) async {},
  );

  test('asks_in_the_language_the_app_is_shown_in', () async {
    var shown = 'de';
    final notices = client(
      (_) => _json({
        'items': <Object>[],
        'unread_count': 0,
        'categories': <Object>[],
      }),
      language: () => shown,
    );

    await notices.list();
    shown = 'en';
    await notices.categories();
    await client((_) => _json({'items': <Object>[], 'unread_count': 0})).list();

    expect(
      [for (final request in requests) request.headers['accept-language']],
      ['de', 'en', null],
    );
  });

  test('a_page_is_read_from_the_list', () async {
    final page = await client(
      (_) => _json({
        'items': [
          {
            'id': _notice,
            'kind': 'photos.album-added',
            'category': 'photos-albums',
            'title': 'New photos',
            'body': '',
            'created_at': '2026-03-02T10:00:00Z',
            'actor': {'id': 'stube:identity:account:bea'},
            'subject': {
              'id': 'stube:photos:album:a1',
              'type': 'photos/album',
              'title': 'Hillside',
              'icon': 'album',
              'deep_link': '/photos/album/a1',
              'updated_at': '2026-03-02T10:00:00Z',
            },
          },
          {
            'id': '${_notice}2',
            'kind': 'x',
            'category': 'x',
            'title': 'Older',
            'body': '',
            'created_at': '2026-03-01T10:00:00Z',
            'read_at': '2026-03-01T11:00:00Z',
            'subject': {
              'id': 'stube:files:folder:f1',
              'type': 'files/folder',
              'title': "Robin's files",
              'shared_space': {
                'owner_name': 'Robin',
                'folders': <String>[],
                'itself': true,
              },
              'icon': 'folder',
              'deep_link': '/files/folder/f1',
              'updated_at': '2026-03-01T10:00:00Z',
            },
          },
        ],
        'next_cursor': 'more',
        'unread_count': 1,
      }),
    ).list(cursor: 'c', limit: 1);

    expect(requests.single.url.path, '/api/v1/notifications');
    expect(requests.single.url.queryParameters, {'cursor': 'c', 'limit': '1'});
    expect(page.nextCursor, 'more');
    expect(page.unread, 1);
    final [first, second] = page.items;
    expect(first.id, _notice);
    expect(first.title, 'New photos');
    expect(first.createdAt, DateTime.utc(2026, 3, 2, 10));
    expect(first.read, isFalse);
    expect(first.subject, (id: 'stube:photos:album:a1', title: 'Hillside'));
    expect(first.actor, (name: null));
    expect(second.read, isTrue);
    expect(first.space, isNull);
    expect(second.space, (owner: 'Robin'));
    expect(second.asRead().space, second.space);
    expect(second.actor, isNull);
  });

  test('marking_read_names_the_notice', () async {
    final left = await client((_) => _json({'updated': 1, 'unread_count': 4}))
        .markRead(_notice);

    expect(left, 4);
    expect(requests.single.method, 'POST');
    expect(requests.single.url.path, '/api/v1/notifications/read');
    expect(jsonDecode(requests.single.body), {
      'ids': [_notice],
    });
  });

  test('dismissing_deletes_the_notice', () async {
    await client((_) => http.Response('', 204)).dismiss(_notice);

    expect(requests.single.method, 'DELETE');
    expect(
      requests.single.url.path,
      '/api/v1/notifications/${Uri.encodeComponent(_notice)}',
    );
    expect(requests.single.headers['idempotency-key'], isNotNull);
  });

  test('a_notice_already_gone_is_not_found', () async {
    await expectLater(
      client(
        (_) => _json({
          'type': 'urn:stube:problem:not-found',
          'title': 'Not found',
          'status': 404,
        }, 404),
      ).dismiss(_notice),
      throwsA(
        isA<StubeProblem>().having(
          (p) => p.type,
          'type',
          'urn:stube:problem:not-found',
        ),
      ),
    );
  });

  test('marking_all_read_says_all', () async {
    final left = await client((_) => _json({'updated': 7, 'unread_count': 0}))
        .markAllRead();

    expect(left, 0);
    expect(requests.single.url.path, '/api/v1/notifications/read');
    expect(jsonDecode(requests.single.body), {'all': true});
  });

  Map<String, Object?> preferences({bool albums = true}) => {
    'categories': [
      {
        'id': 'photos-albums',
        'title': 'Photo albums',
        'channels': {'in_app': albums},
        'source': albums ? 'default' : 'user',
      },
      {
        'id': 'sharing',
        'title': 'Shared with you',
        'channels': {'in_app': true},
        'source': 'default',
      },
    ],
  };

  test('categories_come_with_their_switches', () async {
    final categories = await client((_) => _json(preferences(albums: false)))
        .categories();

    expect(requests.single.method, 'GET');
    expect(requests.single.url.path, '/api/v1/notifications/preferences');
    expect(categories, [
      (id: 'photos-albums', title: 'Photo albums', inApp: false),
      (id: 'sharing', title: 'Shared with you', inApp: true),
    ]);
  });

  test('a_switch_patches_only_its_category', () async {
    final saved = await client((_) => _json(preferences(albums: false)))
        .setCategory('photos-albums', inApp: false);

    expect(requests.single.method, 'PATCH');
    expect(requests.single.url.path, '/api/v1/notifications/preferences');
    expect(jsonDecode(requests.single.body), {
      'categories': {
        'photos-albums': {'in_app': false},
      },
    });
    expect(requests.single.headers['idempotency-key'], isNotNull);
    expect(saved.first.inApp, isFalse);
  });

  test('a_refused_list_is_a_problem', () async {
    await expectLater(
      client(
        (_) => _json({
          'type': 'urn:stube:problem:forbidden',
          'title': 'Forbidden',
          'status': 403,
        }, 403),
      ).list(),
      throwsA(isA<StubeProblem>()),
    );
  });

  test('nothing_is_sent_for_a_session_no_longer_shown', () async {
    final list = client((_) => _json({'updated': 1, 'unread_count': 0}));
    current = false;

    await expectLater(list.markRead(_notice), throwsStateError);
    expect(requests, isEmpty);
  });
}

class _Store implements SecretStore {
  final values = <String, String>{};

  @override
  Future<String?> read(String key) async => values[key];

  @override
  Future<void> write(String key, String value) async => values[key] = value;

  @override
  Future<void> delete(String key) async => values.remove(key);
}
