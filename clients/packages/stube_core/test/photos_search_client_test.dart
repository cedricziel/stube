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

http.Response _problemResponse(
  int status,
  String type, {
  Map<String, String> headers = const {},
}) => http.Response(
  jsonEncode({'type': type, 'title': 'Problem', 'status': status}),
  status,
  headers: {'content-type': 'application/problem+json', ...headers},
);

String _urn(String name) => 'urn:stube:problem:$name';

http.Response _modules(Map<String, bool> enabledById) => _json({
  'items': [
    for (final MapEntry(:key, :value) in enabledById.entries)
      {'id': key, 'enabled': value, 'protocols': <String>[], 'version': '1'},
  ],
});

const _modulesPath = '/api/v1/household/modules';

Future<PhotosSearchFailure> _failureOf(Future<Object?> call) async {
  try {
    await call;
  } on PhotosSearchFailure catch (failure) {
    return failure;
  }
  fail('expected a PhotosSearchFailure');
}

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
    final stored = await SearchSession.open(
      storedSourceTypes: ['photos/asset'],
    );
    addTearDown(stored.dispose);
    expect(stored.session.server.info.searchSourceTypes, ['photos/asset']);
    snapshot = confirmedSnapshot(stored.identity, capabilities: const {});
    await expectNotSent(client(session: stored.session));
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

  test('asks_for_the_servers_default_mode', () async {
    await client().search(query: '  sunset  ');

    expect(seen.single.url.queryParameters, {
      'query': 'sunset',
      'type': 'photos/asset',
    });
  });

  group('still_reading', () {
    Map<String, Object?> status(Object? intelligence) => {
      'intelligence': intelligence,
    };

    test('still_reading_is_what_the_server_says', () async {
      for (final (body, expected) in [
        (status(null), false),
        (
          status({
            'semantic': {'enabled': true, 'reading': true},
          }),
          true,
        ),
        (
          status({
            'semantic': {'enabled': true, 'reading': false},
          }),
          false,
        ),
      ]) {
        answer = (_) async => _json(body);
        expect(await client().stillReading(), expected);
      }
      expect(seen.first.url.path, '/api/photos/v1/status');
      expect(seen.first.headers['authorization'], 'Bearer active-token');
    });

    test('still_reading_is_false_on_a_server_without_the_route', () async {
      answer = (_) async => _problemResponse(404, _urn('not-found'));
      expect(await client().stillReading(), isFalse);
    });

    test('still_reading_fails_for_any_other_refusal', () async {
      answer = (_) async => _problemResponse(503, _urn('unavailable'));
      await expectLater(
        client().stillReading(),
        throwsA(isA<PhotosSearchFailure>()),
      );
    });

    test('still_reading_drops_a_stale_answer', () async {
      final gate = Completer<http.Response>();
      answer = (_) => gate.future;
      final asked = client().stillReading();
      generation++;
      gate.complete(_json(status(null)));
      await expectLater(asked, throwsA(isA<PhotosSearchStale>()));
    });

    test('still_reading_sends_nothing_without_an_account', () async {
      await expectLater(
        client(unbound: true).stillReading(),
        throwsA(isA<PhotosSearchUnavailable>()),
      );
      expect(seen, isEmpty);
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

  group('album search', () {
    const albumId = '018f0f3e-8b2a-7c11-9a4d-aaaaaaaaaaaa';

    Map<String, Object?> albumItem(String id, String title) => {
      'deep_link': '/photos/album/$albumId',
      'icon': 'photos',
      'id': id,
      'score': 1.0,
      'snippet': '',
      'title': title,
      'type': 'photos/album',
      'updated_at': '2026-01-01T00:00:00Z',
    };

    void albumsAnswer(List<Map<String, Object?>> items) {
      answer = (_) async =>
          _json({'facets': <Object?>[], 'facets_exact': true, 'items': items});
    }

    void listed(List<Object?> types) {
      snapshot = confirmedSnapshot(
        account.identity,
        capabilities: {
          'search': {'source_types': types},
        },
      );
    }

    test('album_search_needs_the_album_source', () async {
      expect(client().canSearchAlbums, isFalse);
      listed(['photos/asset', 'photos/album']);
      expect(client().canSearchAlbums, isTrue);
      listed(['photos/album']);
      expect(client().canSearchAlbums, isTrue);
      listed(['photos/asset', 'photos/albums']);
      expect(client().canSearchAlbums, isFalse);
      seen.clear();
      await expectLater(
        client().searchAlbums(query: 'urlaub'),
        throwsA(isA<PhotosSearchUnavailable>()),
      );
      expect(seen, isEmpty);
    });

    test('album_search_sends_the_album_type_and_returns_local_ids', () async {
      listed(['photos/asset', 'photos/album']);
      albumsAnswer([
        albumItem('stube:photos:album:$albumId', 'Urlaub in Ligurien'),
      ]);

      final hits = await client().searchAlbums(query: '  urlaub ');

      expect(seen.single.url.path, '/api/v1/search');
      expect(seen.single.url.queryParameters, {
        'query': 'urlaub',
        'type': 'photos/album',
        'limit': '50',
      });
      expect(seen.single.headers['authorization'], 'Bearer active-token');
      expect(hits.single.albumId, albumId);
      expect(hits.single.title, 'Urlaub in Ligurien');
    });

    test('album_search_never_sends_an_empty_query_or_a_foreign_id', () async {
      listed(['photos/asset', 'photos/album']);
      await expectLater(
        client().searchAlbums(query: '  '),
        throwsArgumentError,
      );
      expect(seen, isEmpty);
      for (final id in [
        'stube:photos:asset:$albumId',
        'stube:photos:album:not-a-uuid',
        albumId,
      ]) {
        albumsAnswer([albumItem(id, 'x')]);
        await expectLater(
          client().searchAlbums(query: 'urlaub'),
          throwsFormatException,
          reason: id,
        );
      }
    });

    test('album_search_drops_a_stale_answer', () async {
      listed(['photos/asset', 'photos/album']);
      final gate = Completer<http.Response>();
      answer = (_) => gate.future;
      final call = client().searchAlbums(query: 'urlaub');
      final outcome = expectLater(call, throwsA(isA<PhotosSearchStale>()));
      generation = 2;
      gate.complete(
        _json({
          'facets': <Object?>[],
          'facets_exact': true,
          'items': <Object?>[],
        }),
      );
      await outcome;
    });

    test('album_search_classifies_a_failure_like_the_photo_search', () async {
      listed(['photos/asset', 'photos/album']);
      answer = (_) async => _problemResponse(503, _urn('unavailable'));
      final failure = await _failureOf(client().searchAlbums(query: 'x'));
      expect(failure.kind, PhotosSearchFailureKind.unavailable);
    });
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

  test('photos_search_stale_calls_throw_the_dedicated_stale_error', () async {
    // A StateError of the transport itself is not a stale call, and is not turned into one.
    answer = (_) => throw StateError('the transport broke');
    await expectLater(
      client().search(query: 'sunset'),
      throwsA(
        isA<StateError>().having(
          (e) => e is PhotosSearchStale,
          'is the stale signal',
          isFalse,
        ),
      ),
    );

    for (final stale in [() => current = false, () => generation++]) {
      final reply = Completer<http.Response>();
      answer = (_) => reply.future;
      final pending = client().search(query: 'sunset');
      await pumpEventQueue();
      stale();
      reply.complete(_page(['stube:photos:asset:$_uuid']));
      await expectLater(pending, throwsA(isA<PhotosSearchStale>()));
      current = true;
    }
    current = false;
    await expectLater(
      client().search(query: 'sunset'),
      throwsA(isA<PhotosSearchStale>()),
    );
    // Still a StateError, so a caller that already drops one keeps working.
    await expectLater(client().search(query: 'sunset'), throwsStateError);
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
      throwsA(
        isA<PhotosSearchFailure>()
            .having(
              (f) => f.kind,
              'kind',
              PhotosSearchFailureKind.reauthenticationRequired,
            )
            .having((f) => (f.cause as StubeProblem).status, 'status', 401),
      ),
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

  // Support lost while a search 401 is in flight (the generation unchanged): the replay is not
  // sent. The during-refresh case is the 401-replay test above.
  final supportLost = <String, void Function()>{
    'failed round': () => snapshot = DiscoverySnapshot(
      identity: account.identity,
      generation: 8,
      status: DiscoveryStatus.failed,
      failure: DiscoveryFailureReason.unreachable,
      lastKnown: {
        'search': {
          'source_types': ['photos/asset'],
        },
      },
    ),
    'pending round': () => snapshot = DiscoverySnapshot(
      identity: account.identity,
      generation: 8,
      status: DiscoveryStatus.pending,
    ),
    'source removed': () =>
        snapshot = confirmedSnapshot(account.identity, capabilities: const {}),
  };

  test(
    'search_in_flight_401_replay_needs_the_snapshot_to_still_list_photos_asset',
    () async {
      for (final MapEntry(key: loss, value: lose) in supportLost.entries) {
        seen.clear();
        snapshot = confirmedSnapshot(account.identity);
        var reauthentications = 0;
        final reply = Completer<http.Response>();
        answer = (_) => reply.future;
        final pending = client(
          onReauthenticationRequired: (_) async => reauthentications++,
        ).search(query: 'sunset');
        await pumpEventQueue();
        lose();
        reply.complete(unauthenticated());
        await expectLater(
          pending,
          throwsA(isA<PhotosSearchUnavailable>()),
          reason: loss,
        );
        expect(seen, hasLength(1), reason: '$loss: no replay');
        expect(reauthentications, 0, reason: loss);
      }
    },
  );

  test('search_terminal_401_caller_sees_the_scoped_problem_or_a_dropped_stale_call', () async {
    answer = (_) async => unauthenticated();

    // The callback leaves the generation alone: the call ends with the scoped problem.
    var reauthentications = 0;
    await expectLater(
      client(onReauthenticationRequired: (_) async => reauthentications++)
          .search(query: 'sunset'),
      throwsA(
        isA<PhotosSearchFailure>()
            .having(
              (f) => f.kind,
              'kind',
              PhotosSearchFailureKind.reauthenticationRequired,
            )
            .having((f) => f.retryable, 'retryable', isFalse),
      ),
    );
    expect(reauthentications, 1);

    // The callback is how the screen learns, and it advances the generation: the in-flight call
    // is then stale, so it ends as a dropped StateError that renders nothing.
    await expectLater(
      client(
        onReauthenticationRequired: (_) async {
          reauthentications++;
          generation++;
        },
      ).search(query: 'sunset'),
      throwsStateError,
    );
    expect(reauthentications, 2);
    expect(current, isTrue, reason: 'the account is never signed out');
  });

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
        throwsA(isA<PhotosSearchFailure>()),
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

  Future<PhotosSearchFailure> failureOfSearch({String? cursor}) =>
      _failureOf(client().search(query: 'sunset', cursor: cursor));

  test(
    'search_429_delays_only_the_limited_request_until_retry_after',
    () async {
      answer = (request) async =>
          request.url.path == '/api/photos/v1/assets/$_uuid/thumbnail/thumb'
          ? http.Response.bytes([1], 200)
          : request.url.queryParameters['cursor'] == 'c1'
          ? _problemResponse(
              429,
              _urn('rate-limited'),
              headers: {'retry-after': '7'},
            )
          : _page(['stube:photos:asset:$_uuid']);

      final failure = await failureOfSearch(cursor: 'c1');
      expect(failure.kind, PhotosSearchFailureKind.rateLimited);
      expect(failure.retryAfter, const Duration(seconds: 7));
      expect(failure.retryable, isTrue);
      expect(seen, hasLength(1), reason: 'no automatic retry');

      // Nothing else waits: a new query and a thumbnail are sent at once.
      expect((await client().search(query: 'other')).hits, hasLength(1));
      await (await client().getThumbnail(assetId: _uuid)).drain<void>();
      expect(seen, hasLength(3));
    },
  );

  test('search_429_without_a_usable_retry_after_has_no_delay', () async {
    answer = (_) async => _problemResponse(
      429,
      _urn('rate-limited'),
      headers: {'retry-after': 'soon'},
    );
    final failure = await failureOfSearch();
    expect(failure.kind, PhotosSearchFailureKind.rateLimited);
    expect(failure.retryAfter, isNull);
  });

  test('search_503_and_transport_failure_retry_only_that_request', () async {
    for (final failing in <Future<http.Response> Function()>[
      () async => _problemResponse(503, _urn('unavailable')),
      () => throw http.ClientException('connection reset'),
    ]) {
      seen.clear();
      var up = false;
      answer = (_) =>
          up ? Future.value(_page(['stube:photos:asset:$_uuid'])) : failing();
      final failure = await failureOfSearch(cursor: 'c1');
      expect(failure.kind, PhotosSearchFailureKind.unavailable);
      expect(failure.retryable, isTrue);
      expect(seen, hasLength(1), reason: 'no automatic retry');

      up = true;
      expect(
        (await client().search(query: 'sunset', cursor: 'c1')).hits,
        hasLength(1),
      );
      expect(seen, hasLength(2), reason: 'only that request was sent again');
      expect(seen.map((r) => r.url.queryParameters['cursor']), ['c1', 'c1']);
    }
  });

  test(
    'search_page_failure_retries_only_that_page_with_the_same_cursor',
    () async {
      var secondPageUp = false;
      answer = (request) async =>
          switch (request.url.queryParameters['cursor']) {
            null => _page(['stube:photos:asset:$_uuid'], next: 'c1'),
            _ when !secondPageUp => _problemResponse(503, _urn('unavailable')),
            _ => _page(['stube:photos:asset:$_uuid']),
          };
      final first = await client().search(query: 'sunset');
      expect(
        await failureOfSearch(cursor: first.nextCursor),
        isA<PhotosSearchFailure>(),
      );
      secondPageUp = true;
      final retried = await client().search(
        query: 'sunset',
        cursor: first.nextCursor,
      );
      expect(retried.hits, hasLength(1));
      expect(seen.map((r) => r.url.queryParameters['cursor']), [
        null,
        'c1',
        'c1',
      ]);
      expect(first.hits, hasLength(1), reason: 'the shown page is untouched');
    },
  );

  test('search_maps_403_429_503_and_invalid_cursor_problems', () async {
    final cases = <(int, String, PhotosSearchFailureKind, bool)>[
      (403, 'forbidden', PhotosSearchFailureKind.denied, false),
      (403, 'household-required', PhotosSearchFailureKind.denied, false),
      (429, 'rate-limited', PhotosSearchFailureKind.rateLimited, true),
      (503, 'unavailable', PhotosSearchFailureKind.unavailable, true),
      (
        400,
        'search:invalid-cursor',
        PhotosSearchFailureKind.invalidCursor,
        false,
      ),
    ];
    for (final (status, name, kind, retryable) in cases) {
      seen.clear();
      answer = (_) async => _problemResponse(status, _urn(name));
      final failure = await failureOfSearch(cursor: 'c1');
      expect(failure.kind, kind, reason: '$status $name');
      expect(failure.retryable, retryable, reason: '$status $name');
      expect(seen, hasLength(1), reason: 'no automatic retry');
      expect(current, isTrue, reason: 'no sign-out');
    }

    // The same statuses without the recognized problem type decide nothing.
    for (final status in [400, 403, 429, 503]) {
      answer = (_) async => _problemResponse(status, 'about:blank');
      final failure = await failureOfSearch(cursor: 'c1');
      expect(failure.kind, PhotosSearchFailureKind.generic, reason: '$status');
    }
  });

  // A status alone never decides: no recognized problem type, or no problem at all.
  final untyped = <String, http.Response>{
    '403 about:blank': _problemResponse(403, 'about:blank'),
    '404 about:blank': _problemResponse(404, 'about:blank'),
    '403 bare': http.Response('Forbidden', 403),
    '404 bare': http.Response('Not found', 404),
    '404 typed not-found': _problemResponse(404, _urn('not-found')),
    '502 proxy page': http.Response(
      '<html>bad gateway</html>',
      502,
      headers: {'content-type': 'text/html'},
    ),
    '200 proxy page': http.Response(
      '<html>login</html>',
      200,
      headers: {'content-type': 'text/html'},
    ),
  };

  test(
    'search_untyped_403_and_404_are_generic_retryable_not_denied_or_disabled',
    () async {
      for (final MapEntry(:key, :value) in untyped.entries.take(4)) {
        answer = (_) async => value;
        final failure = await failureOfSearch();
        expect(failure.kind, PhotosSearchFailureKind.generic, reason: key);
        expect(failure.retryable, isTrue, reason: key);
      }
    },
  );

  test('search_401_without_the_unauthenticated_problem_is_generic_and_never_reauthenticates', () async {
    final unrecognized = <String, http.Response>{
      'untyped problem': _problemResponse(401, 'about:blank'),
      'unrelated problem type': _problemResponse(401, _urn('forbidden')),
      'bare text': http.Response('Unauthorized', 401),
      'proxy page': http.Response(
        '<html>sign in</html>',
        401,
        headers: {'content-type': 'text/html'},
      ),
    };
    for (final MapEntry(:key, :value) in unrecognized.entries) {
      seen.clear();
      var reauthentications = 0;
      answer = (_) async => value;
      final failure = await _failureOf(
        client(onReauthenticationRequired: (_) async => reauthentications++)
            .search(query: 'sunset'),
      );
      expect(failure.kind, PhotosSearchFailureKind.generic, reason: key);
      expect(failure.retryable, isTrue, reason: key);
      expect(reauthentications, 0, reason: '$key: no reauthentication');
      expect(current, isTrue, reason: '$key: no sign-out');
    }
  });

  test('search_503_keeps_retry_after_on_the_failure', () async {
    answer = (_) async => _problemResponse(
      503,
      _urn('unavailable'),
      headers: {'retry-after': '11'},
    );
    final failure = await failureOfSearch();
    expect(failure.kind, PhotosSearchFailureKind.unavailable);
    expect(failure.retryAfter, const Duration(seconds: 11));

    answer = (_) async => _problemResponse(503, _urn('unavailable'));
    expect((await failureOfSearch()).retryAfter, isNull);
  });

  test('search_non_json_error_body_is_a_generic_retryable_error', () async {
    for (final key in ['502 proxy page', '200 proxy page']) {
      answer = (_) async => untyped[key]!;
      final failure = await failureOfSearch();
      expect(failure.kind, PhotosSearchFailureKind.generic, reason: key);
      expect(failure.retryable, isTrue, reason: key);
    }
  });

  // The probe: an empty first page asks the household module list, once.
  void emptyFirstPage(http.Response Function() modules) =>
      answer = (request) async =>
          request.url.path == _modulesPath ? modules() : _page([]);

  /// The first page of an empty search whose probe fails: the page itself succeeded.
  Future<PhotosSearchPage> probeFailedPage(
    http.Response Function() modules,
  ) async {
    emptyFirstPage(modules);
    final page = await client().search(query: 'sunset');
    expect(page.hits, isEmpty);
    expect(
      page.emptiness,
      isNull,
      reason: 'a failed probe is never no matches',
    );
    return page;
  }

  Future<PhotosSearchFailure> probeFailure(
    http.Response Function() modules,
  ) async => (await probeFailedPage(modules)).probeFailure!;

  test(
    'search_empty_first_page_probes_household_modules_not_library_buckets',
    () async {
      emptyFirstPage(() => _modules({'photos': true}));
      final first = await client().search(query: 'sunset');
      expect(first.hits, isEmpty);
      expect(seen.map((r) => r.url.path), ['/api/v1/search', _modulesPath]);
      expect(seen.last.method, 'GET');
      expect(seen.map((r) => r.url.path).join(), isNot(contains('library')));

      seen.clear();
      final continuation = await client().search(query: 'sunset', cursor: 'c1');
      expect(continuation.emptiness, isNull, reason: 'never on a continuation');
      expect(seen, hasLength(1));

      seen.clear();
      answer = (_) async => _page(['stube:photos:asset:$_uuid']);
      expect((await client().search(query: 'sunset')).emptiness, isNull);
      expect(seen, hasLength(1), reason: 'a page with hits is not probed');
    },
  );

  test('search_probe_photos_listed_means_no_matches', () async {
    emptyFirstPage(() => _modules({'files': true, 'photos': true}));
    expect(
      (await client().search(query: 'sunset')).emptiness,
      PhotosSearchEmptiness.noMatches,
    );
  });

  test('search_probe_photos_absent_means_disabled', () async {
    emptyFirstPage(() => _modules({'files': true}));
    expect(
      (await client().search(query: 'sunset')).emptiness,
      PhotosSearchEmptiness.disabled,
    );
  });

  test('search_probe_manager_enabled_false_means_disabled', () async {
    emptyFirstPage(() => _modules({'photos': false}));
    expect(
      (await client().search(query: 'sunset')).emptiness,
      PhotosSearchEmptiness.disabled,
    );
  });

  test('search_probe_401_clears_without_signing_out', () async {
    var reauthentications = 0;
    answer = (request) async => request.url.path == _modulesPath
        ? _problemResponse(401, _urn('unauthenticated'))
        : _page([]);
    final page = await client(
      onReauthenticationRequired: (_) async => reauthentications++,
    ).search(query: 'sunset');
    expect(
      page.probeFailure?.kind,
      PhotosSearchFailureKind.reauthenticationRequired,
    );
    expect(
      page.retryProbe,
      isNull,
      reason: 'a 401 is not retried by the client',
    );
    expect(reauthentications, 1);
    expect(current, isTrue, reason: 'the session was not ended');
  });

  test(
    'search_probe_429_retries_after_retry_after_and_is_not_no_matches',
    () async {
      final failure = await probeFailure(
        () => _problemResponse(
          429,
          _urn('rate-limited'),
          headers: {'retry-after': '3'},
        ),
      );
      expect(failure.kind, PhotosSearchFailureKind.rateLimited);
      expect(failure.retryAfter, const Duration(seconds: 3));
      expect(seen, hasLength(2), reason: 'one search and one probe, no retry');
    },
  );

  test('search_probe_503_unavailable_retries_and_is_not_no_matches', () async {
    final failure = await probeFailure(
      () => _problemResponse(503, _urn('unavailable')),
    );
    expect(failure.kind, PhotosSearchFailureKind.unavailable);
    expect(failure.retryable, isTrue);
    expect(seen, hasLength(2));
  });

  test(
    'search_probe_transport_failure_retries_and_is_not_no_matches',
    () async {
      final failure = await probeFailure(
        () => throw http.ClientException('reset'),
      );
      expect(failure.kind, PhotosSearchFailureKind.unavailable);
      expect(failure.retryable, isTrue);
      expect(seen, hasLength(2));
    },
  );

  test(
    'search_probe_untyped_403_and_404_never_infer_disabled_or_denied',
    () async {
      for (final key in [
        '403 about:blank',
        '403 bare',
        '404 about:blank',
        '404 bare',
      ]) {
        final failure = await probeFailure(() => untyped[key]!);
        expect(failure.kind, PhotosSearchFailureKind.generic, reason: key);
      }
    },
  );

  test(
    'search_probe_typed_403_forbidden_or_household_required_is_denied',
    () async {
      for (final name in ['forbidden', 'household-required']) {
        final failure = await probeFailure(
          () => _problemResponse(403, _urn(name)),
        );
        expect(failure.kind, PhotosSearchFailureKind.denied, reason: name);
        expect(failure.retryable, isFalse);
      }
    },
  );

  test('search_probe_non_json_body_is_retryable', () async {
    for (final key in ['502 proxy page', '200 proxy page']) {
      final failure = await probeFailure(() => untyped[key]!);
      expect(failure.kind, PhotosSearchFailureKind.generic, reason: key);
      expect(failure.retryable, isTrue, reason: key);
    }
  });

  test('search_any_404_on_search_or_probe_is_a_generic_error', () async {
    for (final key in ['404 about:blank', '404 bare', '404 typed not-found']) {
      answer = (_) async => untyped[key]!;
      expect(
        (await failureOfSearch()).kind,
        PhotosSearchFailureKind.generic,
        reason: key,
      );
      expect(
        (await probeFailure(() => untyped[key]!)).kind,
        PhotosSearchFailureKind.generic,
        reason: 'probe $key',
      );
    }
  });

  int searches() => seen.where((r) => r.url.path == '/api/v1/search').length;
  int probes() => seen.where((r) => r.url.path == _modulesPath).length;

  test(
    'search_probe_failure_keeps_the_first_page_and_retries_only_the_probe',
    () async {
      var up = false;
      final page = await probeFailedPage(
        () => up
            ? _modules({'photos': true})
            : _problemResponse(503, _urn('unavailable')),
      );
      expect(page.probeFailure!.kind, PhotosSearchFailureKind.unavailable);
      expect(page.probeFailure!.retryable, isTrue);
      expect((searches(), probes()), (1, 1));

      // A second failure of the retry throws the classified failure and re-sends nothing else.
      await expectLater(
        page.retryProbe!(),
        throwsA(isA<PhotosSearchFailure>()),
      );
      expect((searches(), probes()), (1, 2));

      up = true;
      expect(await page.retryProbe!(), PhotosSearchEmptiness.noMatches);
      expect(
        (searches(), probes()),
        (1, 3),
        reason: 'the search was never re-sent',
      );
    },
  );

  test('search_a_probe_that_still_waits_is_not_sent_and_the_empty_page_is_unknown_not_no_matches', () async {
    emptyFirstPage(() => _modules({'photos': true}));
    Duration? held = const Duration(seconds: 30);
    var consulted = 0;
    final page = await client().search(
      query: 'sunset',
      probeHeldFor: () {
        consulted++;
        return held;
      },
    );

    expect((searches(), probes()), (1, 0), reason: 'the probe is not sent');
    expect(consulted, 1);
    expect(page.emptiness, isNull, reason: 'never no matches while held');
    expect(page.probeFailure!.kind, PhotosSearchFailureKind.rateLimited);
    expect(page.probeFailure!.retryable, isTrue);
    expect(page.probeFailure!.retryAfter, const Duration(seconds: 30));
    expect(page.retryProbe, isNotNull);

    await expectLater(page.retryProbe!(), throwsA(isA<PhotosSearchFailure>()));
    expect(
      (searches(), probes()),
      (1, 0),
      reason: 'a held retry sends nothing',
    );

    held = null;
    expect(await page.retryProbe!(), PhotosSearchEmptiness.noMatches);
    expect(
      (searches(), probes()),
      (1, 1),
      reason: 'after the wait only the probe is sent, never the search',
    );
  });

  test(
    'search_a_held_probe_does_not_touch_a_page_with_hits_or_a_zero_wait',
    () async {
      var consulted = 0;
      final withHits = await client().search(
        query: 'sunset',
        probeHeldFor: () {
          consulted++;
          return const Duration(seconds: 30);
        },
      );
      expect(withHits.hits, isNotEmpty);
      expect(
        consulted,
        0,
        reason: 'a page with hits never asks about the probe',
      );
      expect(probes(), 0);

      emptyFirstPage(() => _modules({'photos': true}));
      for (final over in <Duration?>[
        null,
        Duration.zero,
        const Duration(seconds: -3),
      ]) {
        seen.clear();
        final page = await client().search(
          query: 'sunset',
          probeHeldFor: () => over,
        );
        expect(
          page.emptiness,
          PhotosSearchEmptiness.noMatches,
          reason: '$over',
        );
        expect(probes(), 1);
      }
    },
  );

  test(
    'search_a_held_probe_still_drops_a_stale_call_and_refuses_without_support',
    () async {
      emptyFirstPage(() => _modules({'photos': true}));
      final reply = Completer<http.Response>();
      answer = (request) => request.url.path == _modulesPath
          ? Future.value(_modules({'photos': true}))
          : reply.future;
      final pending = client().search(
        query: 'sunset',
        probeHeldFor: () => const Duration(seconds: 30),
      );
      await pumpEventQueue();
      generation++;
      reply.complete(_page([]));
      await expectLater(pending, throwsA(isA<PhotosSearchStale>()));
      expect(probes(), 0);

      snapshot = DiscoverySnapshot();
      await expectLater(
        client().search(
          query: 'sunset',
          probeHeldFor: () => const Duration(seconds: 30),
        ),
        throwsA(isA<PhotosSearchUnavailable>()),
      );
    },
  );

  test('search_probe_retry_is_stale_after_a_generation_or_session_change_and_sends_nothing', () async {
    for (final stale in [() => generation++, () => current = false]) {
      seen.clear();
      current = true;
      final page = await probeFailedPage(
        () => _problemResponse(503, _urn('unavailable')),
      );
      expect(seen, hasLength(2));
      stale();
      await expectLater(page.retryProbe!(), throwsStateError);
      expect(seen, hasLength(2), reason: 'a stale retry sends nothing');
    }
  });

  test(
    'search_probe_retry_sends_nothing_once_the_snapshot_lost_photos_asset',
    () async {
      final page = await probeFailedPage(
        () => _problemResponse(503, _urn('unavailable')),
      );
      snapshot = confirmedSnapshot(account.identity, capabilities: const {});
      await expectLater(
        page.retryProbe!(),
        throwsA(isA<PhotosSearchUnavailable>()),
      );
      expect(seen, hasLength(2));
    },
  );

  test('search_probe_503_keeps_retry_after_on_the_probe_failure', () async {
    final failure = await probeFailure(
      () => _problemResponse(
        503,
        _urn('unavailable'),
        headers: {'retry-after': '9'},
      ),
    );
    expect(failure.retryAfter, const Duration(seconds: 9));
  });

  test('search_probe_denied_and_a_successful_probe_offer_no_retry', () async {
    final denied = await probeFailedPage(
      () => _problemResponse(403, _urn('forbidden')),
    );
    expect(denied.probeFailure!.kind, PhotosSearchFailureKind.denied);
    expect(denied.retryProbe, isNull);

    emptyFirstPage(() => _modules({'photos': true}));
    final ok = await client().search(query: 'sunset');
    expect((ok.probeFailure, ok.retryProbe), (null, null));
  });

  test('search_probe_result_after_generation_change_is_discarded', () async {
    final reply = Completer<http.Response>();
    answer = (request) => request.url.path == _modulesPath
        ? reply.future
        : Future.value(_page([]));
    final pending = client().search(query: 'sunset');
    await pumpEventQueue();
    expect(seen.map((r) => r.url.path), contains(_modulesPath));
    generation++;
    reply.complete(_modules({'photos': true}));
    await expectLater(pending, throwsStateError);

    final failing = Completer<http.Response>();
    answer = (request) => request.url.path == _modulesPath
        ? failing.future
        : Future.value(_page([]));
    final stale = client().search(query: 'sunset');
    await pumpEventQueue();
    generation++;
    failing.complete(_problemResponse(503, _urn('unavailable')));
    await expectLater(stale, throwsStateError);
  });

  test(
    'search_probe_is_not_sent_once_the_snapshot_lost_photos_asset',
    () async {
      answer = (request) async {
        snapshot = confirmedSnapshot(account.identity, capabilities: const {});
        return _page([]);
      };
      await expectLater(
        client().search(query: 'sunset'),
        throwsA(isA<PhotosSearchUnavailable>()),
      );
      expect(seen, hasLength(1), reason: 'the household probe was not sent');
    },
  );

  // Media stays account-bound: a snapshot without the source does not stop images that results
  // already on screen are loading, nor their 401 replay.
  test('search_thumbnail_and_preview_stay_account_bound_when_the_snapshot_loses_the_source', () async {
    snapshot = confirmedSnapshot(account.identity, capabilities: const {});
    answer = (_) async => http.Response.bytes([1, 2, 3], 200);
    for (final open in <Future<Stream<List<int>>> Function(PhotosSearchClient)>[
      (c) => c.getThumbnail(assetId: _uuid),
      (c) => c.getPreview(assetId: _uuid),
    ]) {
      expect(await (await open(client())).expand((b) => b).toList(), [1, 2, 3]);
    }

    var reauthentications = 0;
    answer = (_) async => unauthenticated();
    seen.clear();
    await expectLater(
      client(onReauthenticationRequired: (_) async => reauthentications++)
          .getThumbnail(assetId: _uuid),
      throwsA(anything),
    );
    expect(seen, hasLength(2), reason: 'the 401 was replayed');
    expect(reauthentications, 1);
  });

  test('server_info_parses_source_types_and_ignores_unknown_members', () {
    Map<String, Object?> doc(Object? search) => {
      'name': 'stube',
      'version': '0.1.0',
      'modules': <Object?>[],
      'search': ?search,
    };

    final info = ServerInfo.fromJson(
      doc({
        'full_text': true,
        'source_types': ['photos/asset', 7, null, 'files/file'],
        'future_member': {'a': 1},
      }),
    );
    expect(info.searchSourceTypes, ['photos/asset', 'files/file']);
    expect(
      ServerInfo.fromJson(info.toJson()).searchSourceTypes,
      info.searchSourceTypes,
    );

    for (final search in <Object?>[
      null,
      <String, Object?>{},
      {'source_types': 'photos/asset'},
      {'source_types': null},
    ]) {
      final bare = ServerInfo.fromJson(doc(search));
      expect(bare.searchSourceTypes, isEmpty, reason: '$search');
      expect(bare.toJson().containsKey('search'), isFalse, reason: '$search');
    }
  });

  // A 200 whose JSON parses but has the wrong shape throws a TypeError out of the generated
  // decoder. Only that decode is turned into a generic failure; the request failure around it,
  // and any other error, keep their own handling.
  final wrongShapes = <String, Object>{
    'a list instead of an object': <Object?>[],
    'items that is not a list': {'items': 'nope'},
    'an item that is not an object': {
      'items': [7],
    },
    'an item without its id': {
      'items': [
        {'title': 'Sunset'},
      ],
    },
  };

  test('search_a_wrong_shape_200_is_a_generic_retryable_failure_on_a_first_page_and_a_continuation', () async {
    for (final MapEntry(:key, :value) in wrongShapes.entries) {
      for (final cursor in <String?>[null, 'c1']) {
        answer = (_) async => _json(value);
        final failure = await failureOfSearch(cursor: cursor);
        expect(
          failure.kind,
          PhotosSearchFailureKind.generic,
          reason: '$key (cursor $cursor)',
        );
        expect(failure.retryable, isTrue, reason: key);
        expect(failure.retryAfter, isNull, reason: key);
      }
    }
  });

  test('search_a_wrong_shape_probe_response_is_a_generic_probe_failure_retried_alone', () async {
    var shape = 0;
    final shapes = <Object>[
      <Object?>[],
      {'items': 'nope'},
      {
        'items': [3],
      },
    ];
    final page = await probeFailedPage(() => _json(shapes[shape]));
    expect(page.probeFailure!.kind, PhotosSearchFailureKind.generic);
    expect(page.probeFailure!.retryable, isTrue);
    expect(page.retryProbe, isNotNull);
    expect((searches(), probes()), (1, 1));
    for (shape = 1; shape < shapes.length; shape++) {
      await expectLater(
        page.retryProbe!(),
        throwsA(
          isA<PhotosSearchFailure>().having(
            (f) => f.kind,
            'kind',
            PhotosSearchFailureKind.generic,
          ),
        ),
      );
    }
    expect((searches(), probes()), (1, 3), reason: 'only the probe is re-sent');
  });

  test(
    'search_a_decode_failure_never_hides_a_stale_call_or_a_typed_problem',
    () async {
      answer = (_) async => _json(<Object?>[]);
      final stale = client().search(query: 'sunset');
      generation++;
      await expectLater(stale, throwsStateError);

      generation = 1;
      answer = (_) async => _problemResponse(403, _urn('forbidden'));
      expect(
        (await failureOfSearch()).kind,
        PhotosSearchFailureKind.denied,
        reason: 'a typed problem is still classified by its type',
      );
      answer = (_) async => _problemResponse(401, _urn('unauthenticated'));
      expect(
        (await failureOfSearch()).kind,
        PhotosSearchFailureKind.reauthenticationRequired,
      );

      snapshot = confirmedSnapshot(account.identity, capabilities: const {});
      seen.clear();
      await expectLater(
        client().search(query: 'sunset'),
        throwsA(isA<PhotosSearchUnavailable>()),
      );
      expect(seen, isEmpty);
    },
  );

  test('search_an_unrelated_programming_error_still_surfaces_and_is_not_masked_as_generic', () async {
    for (final error in <Object>[
      TypeError(),
      ArgumentError('programming'),
      UnsupportedError('programming'),
    ]) {
      final transport = MockClient((request) => throw error);
      transports.add(transport);
      final search = PhotosSearchClient(
        session: account.session,
        httpClient: transport,
        isCurrent: () => current,
        searchGeneration: () => generation,
        snapshot: () => snapshot,
      );
      await expectLater(
        search.search(query: 'sunset'),
        throwsA(same(error)),
        reason: '${error.runtimeType} from the transport',
      );
    }
  });
}
