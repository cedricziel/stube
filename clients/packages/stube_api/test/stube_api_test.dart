import 'dart:convert';
import 'dart:io';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_api/stube_api.dart';
import 'package:test/test.dart';

StubeClient _client(
  Future<http.Response> Function(http.Request request) handler,
) => StubeClient(
  baseUrl: Uri.parse('https://home.example.org'),
  httpClient: MockClient(handler),
);

class _FailingResponseStreamClient extends http.BaseClient {
  final idempotencyKeys = <String?>[];

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    idempotencyKeys.add(request.headers['idempotency-key']);
    if (idempotencyKeys.length == 1) {
      return http.StreamedResponse(
        Stream<List<int>>.error(http.ClientException('connection dropped')),
        200,
      );
    }
    return http.StreamedResponse(const Stream<List<int>>.empty(), 200);
  }
}

http.Response _problem(int status, Map<String, Object?> body) => http.Response(
  jsonEncode(body),
  status,
  headers: {'content-type': 'application/problem+json'},
);

void main() {
  test(
    'generated mutation keeps its own key across transport retries',
    () async {
      final keys = <String?>[];
      final api = _client((request) async {
        keys.add(request.headers['idempotency-key']);
        if (keys.length == 1) throw http.ClientException('lost reply');
        return http.Response(
          '{"id":"i","label":"Milk","revision":2,"checked":true}',
          200,
        );
      });
      final edit = TasksApi(api.forMutation('watch-key'));
      const body = SetShoppingChecked(checked: true, revision: 1);
      await edit.setShoppingChecked(id: 'i', body: body);
      expect(keys, ['"watch-key"', '"watch-key"']);
      await expectLater(
        edit.setShoppingChecked(id: 'j', body: body),
        throwsStateError,
      );
      await TasksApi(api).setShoppingChecked(id: 'k', body: body);
      expect(keys, hasLength(3));
      expect(keys.last, isNot('"watch-key"'));
    },
  );

  test('problem_json_becomes_stube_problem', () async {
    final client = _client(
      (_) async => _problem(404, {
        'type': 'urn:stube:problem:not-found',
        'title': 'Not found',
        'status': 404,
        'detail': 'No such folder',
        'hint': 'create it first',
      }),
    );

    await expectLater(
      client.get<void>('/api/files/v1/folders/x'),
      throwsA(
        isA<StubeProblem>()
            .having(
              (problem) => problem.type,
              'type',
              'urn:stube:problem:not-found',
            )
            .having((problem) => problem.status, 'status', 404)
            .having((problem) => problem.detail, 'detail', 'No such folder')
            .having(
              (problem) => problem.extensions['hint'],
              'hint',
              'create it first',
            ),
      ),
    );
  });

  test('get_stream_returns_binary_bytes_without_json_decoding', () async {
    final bytes = [0x00, 0xff, 0x7b, 0x01];
    final client = _client(
      (_) async => http.Response.bytes(
        bytes,
        200,
        headers: {'content-type': 'application/zip'},
      ),
    );

    final stream = await client.getStream('/api/archive');

    expect(await stream.expand((chunk) => chunk).toList(), bytes);
  });

  test('retry_after_dropped_response_stream_reuses_key', () async {
    final httpClient = _FailingResponseStreamClient();
    final client = StubeClient(
      baseUrl: Uri.parse('https://home.example.org'),
      httpClient: httpClient,
    );

    await client.post<void>('/api/mutation');

    expect(httpClient.idempotencyKeys, hasLength(2));
    expect(httpClient.idempotencyKeys.first, httpClient.idempotencyKeys.last);
  });

  test('non_problem_error_becomes_about_blank', () async {
    final client = _client(
      (_) async =>
          http.Response('boom', 500, headers: {'content-type': 'text/plain'}),
    );

    await expectLater(
      client.get<void>('/api'),
      throwsA(
        isA<StubeProblem>()
            .having((problem) => problem.type, 'type', 'about:blank')
            .having((problem) => problem.status, 'status', 500),
      ),
    );
  });

  test('retry_after_parsed', () async {
    final client = _client(
      (_) async => http.Response(
        jsonEncode({
          'type': 'urn:stube:problem:rate-limited',
          'title': 'Too many requests',
          'status': 429,
        }),
        429,
        headers: {
          'content-type': 'application/problem+json',
          'retry-after': '30',
        },
      ),
    );

    await expectLater(
      client.get<void>('/api'),
      throwsA(
        isA<StubeProblem>().having(
          (problem) => problem.retryAfter,
          'retryAfter',
          const Duration(seconds: 30),
        ),
      ),
    );
  });

  test('retry_after_dropped_connection_reuses_key', () async {
    final keys = <String?>[];
    final client = _client((request) async {
      keys.add(request.headers['idempotency-key']);
      if (keys.length == 1) {
        throw http.ClientException('dropped', request.url);
      }
      return http.Response(
        '{}',
        201,
        headers: {'content-type': 'application/json'},
      );
    });

    await client.post<void>('/api/files/v1/folders', body: {'name': 'Docs'});

    expect(keys, hasLength(2));
    expect(keys.first, isNotNull);
    expect(keys.first, keys.last);
  });

  test('retry_reuses_the_encoded_body', () async {
    final bodies = <String>[];
    final client = _client((request) async {
      bodies.add(request.body);
      if (bodies.length == 1) {
        throw http.ClientException('dropped', request.url);
      }
      return http.Response(
        '{}',
        201,
        headers: {'content-type': 'application/json'},
      );
    });

    await client.post<void>('/api/files/v1/folders', body: {'name': 'Docs'});

    expect(bodies, hasLength(2));
    expect(bodies.first, bodies.last);
  });

  test('recovery_audit_decodes_the_nulls_the_server_sends', () async {
    final api = CoreApi(
      _client(
        (_) async => http.Response(
          jsonEncode({
            'items': <Map<String, Object?>>[
              {
                'id': '01930000-0000-7000-8000-000000000001',
                'account': null,
                'issued_by': null,
                'issued_at': '2026-12-07T00:00:00Z',
                'used_at': null,
              },
              {
                'id': '01930000-0000-7000-8000-000000000002',
                'account': {
                  'id':
                      'stube:core:account:01930000-0000-7000-8000-000000000003',
                  'display_name': 'Mia',
                },
                'issued_by': {
                  'id':
                      'stube:core:account:01930000-0000-7000-8000-000000000004',
                  'display_name': 'Olga',
                },
                'issued_at': '2026-12-07T01:00:00Z',
                'used_at': '2026-12-07T02:00:00Z',
              },
            ],
            'next_cursor': null,
          }),
          200,
          headers: {'content-type': 'application/json'},
        ),
      ),
    );

    final audit = await api.listRecoveryAudit();

    expect(audit.nextCursor, isNull);
    expect(audit.items, hasLength(2));
    expect(audit.items.first.account, isNull);
    expect(audit.items.first.issuedBy, isNull);
    expect(audit.items.first.usedAt, isNull);
    expect(audit.items.last.account?.displayName, 'Mia');
    expect(audit.items.last.usedAt, '2026-12-07T02:00:00Z');
  });

  test('join_rule_decodes_a_null_claim', () async {
    final api = CoreApi(
      _client(
        (_) async => http.Response(
          jsonEncode({
            'items': <Map<String, Object?>>[
              {
                'id': '01930000-0000-7000-8000-000000000005',
                'provider_id': '01930000-0000-7000-8000-000000000006',
                'match_kind': 'email_domain',
                'claim': null,
                'value': 'family.example',
                'role': 'member',
                'status': 'pending',
              },
            ],
            'providers': <Map<String, Object?>>[],
          }),
          200,
          headers: {'content-type': 'application/json'},
        ),
      ),
    );

    final rules = await api.listJoinRules();

    expect(rules.items.single.claim, isNull);
  });

  test('bearer_token_requires_https_or_loopback', () async {
    final client = StubeClient(
      baseUrl: Uri.parse('http://home.example.org'),
      httpClient: MockClient(
        (_) async => http.Response(
          '{}',
          200,
          headers: {'content-type': 'application/json'},
        ),
      ),
      bearerToken: () => 'secret',
    );

    await expectLater(client.get<void>('/api'), throwsA(isA<StateError>()));
  });

  test('caller_key_is_sent_quoted', () async {
    String? sent;
    final client = _client((request) async {
      sent = request.headers['idempotency-key'];
      return http.Response(
        '{}',
        201,
        headers: {'content-type': 'application/json'},
      );
    });

    await client.post<void>(
      '/api/files/v1/folders',
      body: {'name': 'Docs'},
      idempotencyKey: 'k1',
    );

    expect(sent, '"k1"');
  });

  test('idempotency_key_escapes_quotes', () async {
    String? sent;
    final client = _client((request) async {
      sent = request.headers['idempotency-key'];
      return http.Response(
        '{}',
        201,
        headers: {'content-type': 'application/json'},
      );
    });

    await client.post<void>(
      '/api/files/v1/folders',
      body: {'name': 'Docs'},
      idempotencyKey: r'a"b\c',
    );

    expect(sent, r'"a\"b\\c"');
  });

  test('stalled_cursor_fails', () async {
    final client = _client(
      (_) async => http.Response(
        jsonEncode({'items': <int>[], 'next_cursor': 'a'}),
        200,
        headers: {'content-type': 'application/json'},
      ),
    );

    await expectLater(
      client
          .pages<int>('/api/files/v1/folders', item: (Object? json) => 0)
          .toList(),
      throwsA(isA<FormatException>()),
    );
  });

  test('problem_content_type_is_case_insensitive_and_utf8', () async {
    final client = _client(
      (_) async => http.Response.bytes(
        utf8.encode(
          jsonEncode({
            'type': 'urn:stube:problem:validation',
            'title': 'Ungültig',
            'status': 400,
            'detail': 'Grüße',
          }),
        ),
        400,
        headers: {'content-type': 'Application/Problem+JSON; charset=utf-8'},
      ),
    );

    await expectLater(
      client.get<void>('/api'),
      throwsA(
        isA<StubeProblem>()
            .having(
              (problem) => problem.type,
              'type',
              'urn:stube:problem:validation',
            )
            .having((problem) => problem.title, 'title', 'Ungültig')
            .having((problem) => problem.detail, 'detail', 'Grüße'),
      ),
    );
  });

  test('page_stream_follows_cursor_three_requests', () async {
    var requests = 0;
    final client = _client((request) async {
      requests++;
      final cursor = request.url.queryParameters['cursor'];
      final page = switch (cursor) {
        null => {
          'items': List<int>.generate(50, (index) => index),
          'next_cursor': 'a',
        },
        'a' => {
          'items': List<int>.generate(50, (index) => 50 + index),
          'next_cursor': 'b',
        },
        _ => {
          'items': List<int>.generate(20, (index) => 100 + index),
          'next_cursor': null,
        },
      };
      return http.Response(
        jsonEncode(page),
        200,
        headers: {'content-type': 'application/json'},
      );
    });

    final items = await client
        .pages<int>(
          '/api/files/v1/folders',
          item: (Object? json) => json! as int,
        )
        .toList();

    expect(items, hasLength(120));
    expect(requests, 3);
  });

  test('stale_if_match_throws_412_problem', () async {
    String? ifMatch;
    final client = _client((request) async {
      ifMatch = request.headers['if-match'];
      return _problem(412, {
        'type': 'urn:stube:problem:precondition-failed',
        'title': 'Precondition failed',
        'status': 412,
      });
    });

    await expectLater(
      client.patch<void>(
        '/api/files/v1/folders/x',
        body: {'name': 'New'},
        ifMatch: '"7"',
      ),
      throwsA(
        isA<StubeProblem>()
            .having((problem) => problem.status, 'status', 412)
            .having(
              (problem) => problem.type,
              'type',
              'urn:stube:problem:precondition-failed',
            ),
      ),
    );
    expect(ifMatch, '"7"');
  });

  test('decodes_externally_tagged_enum_from_fixture', () async {
    final fixture = jsonDecode(
      File('../../tools/stube_api_gen/test/fixtures/utoipa.json')
          .readAsStringSync(),
    ) as Map<String, Object?>;
    final schemas = (fixture['components']! as Map)['schemas']! as Map;
    expect((schemas['Entry']! as Map)['oneOf'], isA<List<Object?>>());

    final client = _client(
      (_) async => http.Response(
        jsonEncode({
          'Deleted': {'id': '42'},
        }),
        200,
        headers: {'content-type': 'application/json', 'etag': '"7"'},
      ),
    );

    final entry = await client.get<Entry>(
      '/api/files/v1/entries/42',
      decode: (Object? json) => Entry.fromJson(json),
    );

    expect(entry, isA<EntryDeleted>());
    expect((entry as EntryDeleted).id, '42');
  });
}

/// The externally tagged enum shape the fixture pins.
sealed class Entry {
  /// A variant value.
  const Entry();

  /// Decodes either variant.
  factory Entry.fromJson(Object? json) {
    final map = json! as Map<String, dynamic>;
    final key = map.keys.single;
    return switch (key) {
      'Created' => EntryCreated.fromJson(map[key]),
      'Deleted' => EntryDeleted.fromJson(map[key]),
      _ => throw FormatException('unknown Entry variant $key'),
    };
  }

  /// The wire value.
  Map<String, dynamic> toJson();
}

/// The `Created` variant.
final class EntryCreated extends Entry {
  /// Creates a created entry.
  EntryCreated(this.id);

  /// Decodes the variant.
  EntryCreated.fromJson(Object? json)
    : id = (json! as Map<String, dynamic>)['id']! as String;

  /// The entry id.
  final String id;

  @override
  Map<String, dynamic> toJson() => {
    'Created': {'id': id},
  };
}

/// The `Deleted` variant.
final class EntryDeleted extends Entry {
  /// Creates a deleted entry.
  EntryDeleted(this.id);

  /// Decodes the variant.
  EntryDeleted.fromJson(Object? json)
    : id = (json! as Map<String, dynamic>)['id']! as String;

  /// The entry id.
  final String id;

  @override
  Map<String, dynamic> toJson() => {
    'Deleted': {'id': id},
  };
}
