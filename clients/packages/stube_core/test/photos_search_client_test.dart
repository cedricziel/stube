import 'dart:async';
import 'dart:convert';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_core/stube_core.dart';
import 'package:test/test.dart';

import 'support/search_session.dart';

const _uuid = '018f0f3e-8b2a-7c11-9a4d-6d10a2b3c4d5';
const _problem =
    '{"type":"urn:stube:problem:unauthenticated","title":"Sign in","status":401}';

http.Response _json(Object body, [int status = 200]) => http.Response(
  jsonEncode(body),
  status,
  headers: {'content-type': 'application/json'},
);

Map<String, Object?> _item(String id) => {
  'deep_link': '/photos',
  'icon': 'photo',
  'id': id,
  'mime': 'image/jpeg',
  'score': 1.0,
  'snippet': '',
  'title': 'Sunset',
  'type': 'photos/asset',
  'updated_at': '2026-01-01T00:00:00Z',
};

http.Response _page(List<String> ids, {String? next}) => _json({
  'facets': <Object?>[],
  'facets_exact': true,
  'items': [for (final id in ids) _item(id)],
  'next_cursor': ?next,
});

void main() {
  late SearchSession account;
  late DiscoverySnapshot snapshot;
  late List<http.Request> seen;
  late Future<http.Response> Function(http.Request) answer;
  var generation = 1;
  var current = true;
  var refreshes = 0;
  void Function()? duringRefresh;
  final transports = <http.Client>[];

  PhotosSearchClient client({
    AccountSession? session,
    bool unbound = false,
    Future<void> Function(AccountSession)? onReauthenticationRequired,
  }) {
    final transport = MockClient((request) {
      seen.add(request);
      return answer(request);
    });
    transports.add(transport);
    return PhotosSearchClient(
      session: unbound ? null : session ?? account.session,
      httpClient: transport,
      isCurrent: () => current,
      searchGeneration: () => generation,
      snapshot: () => snapshot,
      onReauthenticationRequired: onReauthenticationRequired,
    );
  }

  setUp(() async {
    refreshes = 0;
    duringRefresh = null;
    account = await SearchSession.open(
      refresh: () {
        refreshes++;
        duringRefresh?.call();
        return SearchSession.refreshed();
      },
    );
    snapshot = confirmedSnapshot(account.identity);
    seen = [];
    answer = (_) async => _page(['stube:photos:asset:$_uuid']);
    generation = 1;
    current = true;
  });

  tearDown(() async {
    for (final transport in transports) {
      transport.close();
    }
    transports.clear();
    await account.dispose();
  });

  Future<void> expectNotSent(PhotosSearchClient search) async {
    expect(search.canSearch, isFalse);
    await expectLater(
      search.search(query: 'sunset'),
      throwsA(isA<PhotosSearchUnavailable>()),
    );
    expect(seen, isEmpty);
  }

  test('search_supported_only_when_discovery_lists_photos_asset_source', () {
    expect(client().canSearch, isTrue);
    for (final types in [
      <Object?>[],
      ['files/file'],
      ['photos/albums'],
    ]) {
      snapshot = confirmedSnapshot(
        account.identity,
        capabilities: {
          'search': {'source_types': types},
        },
      );
      expect(client().canSearch, isFalse, reason: '$types');
    }
    snapshot = confirmedSnapshot(
      account.identity,
      capabilities: {'search': <String, Object?>{}},
    );
    expect(client().canSearch, isFalse, reason: 'no source_types member');
  });

  test('search_support_reads_source_types_only_from_the_current_confirmed_snapshot', () async {
    const search = {
      'source_types': ['photos/asset'],
    };
    final other = DiscoveryIdentity(
      origin: Uri.parse('https://other.example.test'),
      accountKey: account.identity.accountKey,
    );
    final otherAccount = DiscoveryIdentity(
      origin: account.identity.origin,
      accountKey: 'another-account',
    );
    final candidates = <String, DiscoverySnapshot>{
      'failed round that supported it before': DiscoverySnapshot(
        identity: account.identity,
        generation: 2,
        status: DiscoveryStatus.failed,
        failure: DiscoveryFailureReason.unreachable,
        lastKnown: {'search': search},
      ),
      'pending round that supported it before': DiscoverySnapshot(
        identity: account.identity,
        generation: 2,
        status: DiscoveryStatus.pending,
        lastKnown: {'search': search},
      ),
      'idle': DiscoverySnapshot(),
      'another origin confirmed': confirmedSnapshot(other),
      'another account confirmed': confirmedSnapshot(otherAccount),
      'bound elsewhere, confirmation names this account': DiscoverySnapshot(
        identity: other,
        generation: 7,
        status: DiscoveryStatus.succeeded,
        confirmation: DiscoveryConfirmation(account.identity, 7),
        capabilities: {'search': search},
      ),
      'bound here, confirmation names another account': DiscoverySnapshot(
        identity: account.identity,
        generation: 7,
        status: DiscoveryStatus.succeeded,
        confirmation: DiscoveryConfirmation(otherAccount, 7),
        capabilities: {'search': search},
      ),
    };
    for (final MapEntry(:key, :value) in candidates.entries) {
      snapshot = value;
      await expectNotSent(client());
      if (key.contains('before')) {
        expect(
          value.capability('search').offered,
          isTrue,
          reason: 'offered would have said yes: only confirmed counts',
        );
      }
    }
    // Stored server info is never consulted: it lists Photos here, the snapshot does not.
    expect(account.session.server.info.modules, isEmpty);
    snapshot = confirmedSnapshot(account.identity, capabilities: const {});
    await expectNotSent(client());
  });

  test('search_unsupported_and_not_sent_for_a_same_version_server_without_the_source', () async {
    snapshot = confirmedSnapshot(
      account.identity,
      capabilities: {
        'search': {
          'source_types': ['files/file'],
        },
      },
    );
    await expectNotSent(client());
  });

  test(
    'search_unsupported_and_not_sent_when_discovery_has_no_search_capability',
    () async {
      snapshot = confirmedSnapshot(account.identity, capabilities: const {});
      await expectNotSent(client());
    },
  );

  test('search_uses_active_account_and_photos_asset_type', () async {
    final page = await client().search(query: 'sunset');

    expect(seen, hasLength(1));
    expect(seen.single.url.path, '/api/v1/search');
    expect(seen.single.url.queryParameters['type'], 'photos/asset');
    expect(seen.single.headers['authorization'], 'Bearer active-token');
    expect(seen.single.url.origin, 'https://photos.example.test');
    expect(page.hits.single.assetId, _uuid);
  });

  test('search_sends_lexical_mode_and_trimmed_query_only', () async {
    await client().search(query: '  sunset  ');

    expect(seen.single.url.queryParameters, {
      'query': 'sunset',
      'type': 'photos/asset',
      'mode': 'lexical',
    });
  });

  test('search_never_sends_an_empty_query', () async {
    final search = client();
    for (final query in ['', '   ', '\n\t ']) {
      await expectLater(search.search(query: query), throwsArgumentError);
    }
    expect(seen, isEmpty);
  });

  test('search_converts_global_ids_and_rejects_foreign_ids', () async {
    final page = await client().search(query: 'sunset');
    expect(page.hits.single.assetId, _uuid);
    expect(page.hits.single.title, 'Sunset');
    expect(page.hits.single.mime, 'image/jpeg');

    for (final id in [
      'stube:files:file:$_uuid',
      'stube:photos:album:$_uuid',
      'stube:photos:asset:not-a-uuid',
      'stube:photos:asset:',
      _uuid,
      '',
    ]) {
      answer = (_) async => _page(['stube:photos:asset:$_uuid', id]);
      await expectLater(
        client().search(query: 'sunset'),
        throwsFormatException,
        reason: id,
      );
    }
  });

  test('search_rejects_non_account_sessions_without_requests', () async {
    await expectNotSent(client(unbound: true));
    await expectLater(
      client(unbound: true).getThumbnail(assetId: _uuid),
      throwsA(isA<PhotosSearchUnavailable>()),
    );
    expect(seen, isEmpty);
  });

  test('search_discards_stale_session_and_generation_results', () async {
    for (final stale in [() => current = false, () => generation++]) {
      final reply = Completer<http.Response>();
      answer = (_) => reply.future;
      final pending = client().search(query: 'sunset');
      await pumpEventQueue();
      expect(seen, isNotEmpty);
      stale();
      reply.complete(_page(['stube:photos:asset:$_uuid']));
      await expectLater(pending, throwsStateError);
      current = true;
      seen.clear();
    }

    current = false;
    await expectLater(client().search(query: 'sunset'), throwsStateError);
    expect(seen, isEmpty, reason: 'a stale session sends nothing');
  });

  test('search_discards_stale_errors', () async {
    for (final stale in [() => current = false, () => generation++]) {
      final reply = Completer<http.Response>();
      answer = (_) => reply.future;
      final pending = client().search(query: 'sunset');
      await pumpEventQueue();
      stale();
      reply.complete(http.Response('{}', 500));
      await expectLater(pending, throwsStateError);
      current = true;
    }
  });

  test('search_terminal_401_surfaces_without_signing_out_account', () async {
    var reauthentications = 0;
    answer = (_) async => http.Response(
      _problem,
      401,
      headers: {'content-type': 'application/problem+json'},
    );

    await expectLater(
      client(onReauthenticationRequired: (_) async => reauthentications++)
          .search(query: 'sunset'),
      throwsA(isA<StubeProblem>().having((p) => p.status, 'status', 401)),
    );

    expect(seen, hasLength(2), reason: 'the request and one replay');
    expect(reauthentications, 1);
    expect(current, isTrue, reason: 'the session was not ended');
  });

  test(
    'search_401_calls_scoped_reauthentication_once_and_clears_the_generation',
    () async {
      var reauthentications = 0;
      answer = (_) async => http.Response(
        _problem,
        401,
        headers: {'content-type': 'application/problem+json'},
      );

      await expectLater(
        client(
          onReauthenticationRequired: (_) async {
            reauthentications++;
            generation++;
          },
        ).search(query: 'sunset'),
        throwsStateError,
      );

      expect(reauthentications, 1);
      expect(generation, 2, reason: 'the screen generation moved on');
    },
  );

  test('search_thumbnail_uses_active_session_without_a_version', () async {
    answer = (_) async => http.Response.bytes([1, 2, 3], 200);

    for (final (open, variant)
        in <(Future<Stream<List<int>>> Function(PhotosSearchClient), String)>[
          ((c) => c.getThumbnail(assetId: _uuid), 'thumb'),
          ((c) => c.getPreview(assetId: _uuid), 'preview'),
        ]) {
      seen.clear();
      final bytes = await (await open(client())).expand((b) => b).toList();
      expect(bytes, [1, 2, 3]);
      expect(
        seen.single.url.path,
        '/api/photos/v1/assets/$_uuid/thumbnail/$variant',
      );
      expect(seen.single.url.queryParameters.containsKey('v'), isFalse);
      expect(seen.single.headers['authorization'], 'Bearer active-token');
    }
  });

  // A 401 that reaches the client after the screen or the session moved on must neither refresh
  // the token, replay the request nor ask for reauthentication; the same flow in the current
  // generation does all three. Both use the real `unauthenticated` problem.
  http.Response unauthenticated() => http.Response(
    _problem,
    401,
    headers: {'content-type': 'application/problem+json'},
  );

  final inFlight = <String, Future<Object?> Function(PhotosSearchClient)>{
    'search': (c) => c.search(query: 'sunset'),
    'thumbnail': (c) => c.getThumbnail(assetId: _uuid),
  };

  for (final MapEntry(:key, :value) in inFlight.entries) {
    test(
      'search_in_flight_${key}_401_is_live_in_the_current_generation',
      () async {
        var reauthentications = 0;
        answer = (_) async => unauthenticated();
        await expectLater(
          value(
            client(
              onReauthenticationRequired: (_) async => reauthentications++,
            ),
          ),
          throwsA(anything),
        );
        expect(refreshes, 1, reason: 'the token was refreshed');
        expect(seen, hasLength(2), reason: 'and the request replayed');
        expect(reauthentications, 1, reason: 'then reauthentication asked for');
      },
    );

    test(
      'search_in_flight_${key}_stale_401_does_not_refresh_replay_or_reauthenticate',
      () async {
        for (final stale in [() => current = false, () => generation++]) {
          seen.clear();
          var reauthentications = 0;
          final reply = Completer<http.Response>();
          answer = (_) => reply.future;
          final pending = value(
            client(
              onReauthenticationRequired: (_) async => reauthentications++,
            ),
          );
          await pumpEventQueue();
          stale();
          reply.complete(unauthenticated());
          await expectLater(pending, throwsStateError);
          current = true;
          expect(refreshes, 0, reason: 'no token refresh');
          expect(seen, hasLength(1), reason: 'no replay');
          expect(reauthentications, 0, reason: 'no reauthentication');
        }
      },
    );
  }

  // The replay after a token refresh is a new search send: it needs the current snapshot to
  // still confirm `photos/asset` for this account when the refresh has finished, with the
  // generation unchanged. Observed through the token endpoint and the recorded requests.
  test(
    'search_401_replay_after_refresh_needs_support_at_the_moment_of_the_send',
    () async {
      answer = (_) async => unauthenticated();

      // Support persists through the refresh: the replay is sent exactly once.
      var reauthentications = 0;
      await expectLater(
        client(onReauthenticationRequired: (_) async => reauthentications++)
            .search(query: 'sunset'),
        throwsA(isA<StubeProblem>()),
      );
      expect(refreshes, 1);
      expect(seen, hasLength(2), reason: 'the request and exactly one replay');

      // Support is lost while the token is being refreshed; the generation never changes.
      final losses = <String, void Function()>{
        'source removed': () => snapshot = confirmedSnapshot(
          account.identity,
          capabilities: const {},
        ),
        'round pending': () => snapshot = DiscoverySnapshot(
          identity: account.identity,
          generation: 8,
          status: DiscoveryStatus.pending,
        ),
        'round failed': () => snapshot = DiscoverySnapshot(
          identity: account.identity,
          generation: 8,
          status: DiscoveryStatus.failed,
          failure: DiscoveryFailureReason.unreachable,
        ),
        'unbound': () => snapshot = DiscoverySnapshot(),
      };
      for (final MapEntry(key: loss, value: lose) in losses.entries) {
        seen.clear();
        refreshes = 0;
        reauthentications = 0;
        snapshot = confirmedSnapshot(account.identity);
        duringRefresh = lose;
        await expectLater(
          client(onReauthenticationRequired: (_) async => reauthentications++)
              .search(query: 'sunset'),
          throwsA(isA<PhotosSearchUnavailable>()),
          reason: loss,
        );
        expect(refreshes, 1, reason: '$loss: the refresh ran');
        expect(
          seen,
          hasLength(1),
          reason: '$loss: no search send after the refresh',
        );
        expect(reauthentications, 0, reason: loss);
        expect(generation, 1, reason: '$loss: the generation did not move');
      }
    },
  );

  test(
    'search_thumbnail_and_preview_clients_never_end_the_session_on_401',
    () async {
      answer = (_) async => http.Response(
        _problem,
        401,
        headers: {'content-type': 'application/problem+json'},
      );

      for (final open
          in <Future<Stream<List<int>>> Function(PhotosSearchClient)>[
            (c) => c.getThumbnail(assetId: _uuid),
            (c) => c.getPreview(assetId: _uuid),
          ]) {
        var reauthentications = 0;
        await expectLater(
          open(
            client(
              onReauthenticationRequired: (_) async => reauthentications++,
            ),
          ),
          throwsA(isA<StubeProblem>().having((p) => p.status, 'status', 401)),
        );
        expect(reauthentications, 1, reason: 'scoped, not a sign-out');
      }
      expect(current, isTrue);
    },
  );

  test('search_cursor_is_forwarded_and_no_next_cursor_ends_paging', () async {
    answer = (_) async =>
        _page(['stube:photos:asset:$_uuid'], next: 'sealed-2');
    final first = await client().search(query: 'sunset');
    expect(seen.single.url.queryParameters.containsKey('cursor'), isFalse);
    expect(first.nextCursor, 'sealed-2');

    answer = (_) async => _page(['stube:photos:asset:$_uuid']);
    final last = await client().search(
      query: 'sunset',
      cursor: first.nextCursor,
    );
    expect(seen.last.url.queryParameters['cursor'], 'sealed-2');
    expect(last.nextCursor, isNull);
  });
}
