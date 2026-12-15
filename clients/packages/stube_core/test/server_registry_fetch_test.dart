import 'dart:async';
import 'dart:convert';

import 'package:fake_async/fake_async.dart';
import 'package:http/http.dart' as http;
import 'package:stube_core/stube_core.dart';
import 'package:test/test.dart';

import 'support/discovery_wire.dart';

typedef _Reason = DiscoveryFailureReason;

Future<DiscoveryFetch> _fetch(
  http.Client wire, {
  bool Function()? isCurrent,
  Server? Function()? storedNow,
  Future<void>? abandoned,
  ServerStorage? storage,
}) => registryOn(wire, storage: storage).fetchDiscovery(
  Uri.parse(home),
  isCurrent: isCurrent ?? () => true,
  storedNow: storedNow ?? () => server(),
  abandoned: abandoned ?? Completer<void>().future,
);

Wire _answering(http.StreamedResponse Function() reply) =>
    Wire((_) async => reply());

typedef _Nest = ({String open, String close, int depth});
const _lists = (open: '[', close: ']', depth: 120000);
const _maps = (open: '{"a":', close: '}', depth: 40000);

/// A discovery document whose `search` capability is nested [nest] levels deep, small enough for
/// the 256 KiB cap, with [overrides] replacing members.
String _deepDocument(_Nest nest, [Map<String, Object?> overrides = const {}]) {
  final head = jsonEncode(doc()..addAll(overrides));
  final text = head.replaceFirst(
    RegExp(r'}$'),
    ',"search":{"a":${nest.open * nest.depth}1${nest.close * nest.depth}}}',
  );
  expect(text.length, lessThan(256 * 1024), reason: 'inside the size cap');
  return text;
}

/// Walks the nesting without recursion and returns how many containers it saw, failing the
/// test if any is modifiable.
int _levelsAllUnmodifiable(Object? root) {
  var seen = 0;
  var node = root;
  while (node is Map || node is List) {
    seen++;
    if (node is Map) {
      expect(node.clear, throwsUnsupportedError);
      node = node.values.first;
    } else if (node is List) {
      expect(node.clear, throwsUnsupportedError);
      node = node.first;
    }
  }
  return seen;
}

void main() {
  group('capabilities', () {
    test('fetch_returns_capability_members_and_omits_the_reserved_name_version_public_url_modules_and_links_members', () async {
      final wire = _answering(
        () => reply(
          200,
          doc(
            extra: {
              'search': {
                'source_types': ['photos/asset'],
              },
              'mcp': {'path': '/mcp'},
            },
          ),
        ),
      );
      final result = await _fetch(wire) as DiscoveryFetched;
      expect(result.capabilities.keys, unorderedEquals(['search', 'mcp']));
      expect(() => result.capabilities['x'] = {}, throwsUnsupportedError);
      expect(
        () => (result.capabilities['search']!['source_types']! as List).add(1),
        throwsUnsupportedError,
      );
    });

    test(
      'fetch_of_a_document_without_capability_members_is_empty_not_failed',
      () async {
        final result = await _fetch(
          _answering(() => reply(200, doc())),
        ) as DiscoveryFetched;
        expect(result.capabilities, isEmpty);
      },
    );

    test('only_top_level_object_members_named_lowercase_dash_are_capabilities_and_beta_true_list_and_bad_name_are_ignored', () async {
      final result = await _fetch(
        _answering(
          () => reply(
            200,
            doc(
              extra: {
                'beta': true,
                'list': [1],
                'Bad': {'a': 1},
                '9x': {'a': 1},
                'under_score': {'a': 1},
                'ok-name1': {'a': 1},
              },
            ),
          ),
        ),
      ) as DiscoveryFetched;
      expect(result.capabilities.keys, ['ok-name1']);
    });

    test(
      'a_typed_mcp_member_that_is_not_an_object_is_not_a_stube_document',
      () async {
        final result = await _fetch(
          _answering(() => reply(200, doc(extra: {'mcp': 'x'}))),
        );
        expect(result, failed(_Reason.notAStubeDocument));
      },
    );

    test(
      'non_string_link_values_are_skipped_as_server_info_skips_them',
      () async {
        final body = doc();
        (body['links']! as Map<String, Object?>)['extra'] = 5;
        expect(
          await _fetch(_answering(() => reply(200, body))),
          isA<DiscoveryFetched>(),
        );
      },
    );

    test('a_malformed_modules_entry_is_not_a_stube_document', () async {
      for (final bad in [
        {
          'modules': [5],
        },
        {'modules': 'x'},
        {'name': 3},
        {'version': 3},
        {
          'links': {'openid-configuration': 'http://['},
        },
        {'links': 'x'},
        {'public_url': 'http://['},
      ]) {
        final body = doc()..addAll(bad);
        var reads = 0;
        expect(
          await _fetch(
            _answering(() => reply(200, body)),
            storedNow: () => ++reads > 0 ? server() : null,
          ),
          failed(_Reason.notAStubeDocument),
          reason: '$bad',
        );
        expect(reads, 1, reason: 'no identity comparison for $bad');
      }
    });

    test('a_deeply_nested_valid_capability_under_the_cap_is_fetched_deeply_unmodifiable_with_no_uncaught_error_and_no_wait_for_the_deadline', () {
      for (final nest in [_lists, _maps]) {
        fakeAsync((async) {
          final errors = <Object>[];
          DiscoveryFetch? result;
          runZonedGuarded(
            () =>
                _fetch(_answering(() => reply(200, _deepDocument(nest))))
                    .then((r) => result = r),
            (error, _) => errors.add(error),
          );
          async.flushMicrotasks();
          expect(errors, isEmpty, reason: nest.open);
          expect(async.pendingTimers, isEmpty);
          final capability =
              (result! as DiscoveryFetched).capabilities['search']!;
          expect(_levelsAllUnmodifiable(capability), nest.depth + 1);
        });
      }
    });

    test('deep_nesting_that_also_breaks_a_contract_rule_is_still_not_a_stube_document_by_that_rule', () {
      for (final broken in [
        {'name': 3},
        {'version': 3},
        {'modules': 'x'},
        {'mcp': 'x'},
        {'links': 'x'},
      ]) {
        fakeAsync((async) {
          final errors = <Object>[];
          DiscoveryFetch? result;
          runZonedGuarded(
            () => _fetch(
              _answering(() => reply(200, _deepDocument(_lists, broken))),
            ).then((r) => result = r),
            (error, _) => errors.add(error),
          );
          async.flushMicrotasks();
          expect(errors, isEmpty, reason: '$broken');
          expect(result, failed(_Reason.notAStubeDocument), reason: '$broken');
        });
      }
    });

    test(
      'capabilities_are_unmodifiable_at_every_level_of_ordinary_nesting',
      () async {
        final result = await _fetch(
          _answering(
            () => reply(
              200,
              doc(
                extra: {
                  'search': {
                    'a': [
                      {
                        'b': [1],
                      },
                    ],
                  },
                },
              ),
            ),
          ),
        ) as DiscoveryFetched;
        final entry =
            (result.capabilities['search']!['a']! as List).first as Map;
        expect(() => entry['c'] = 1, throwsUnsupportedError);
        expect(() => (entry['b']! as List).add(2), throwsUnsupportedError);
      },
    );

    test('normalized_origin_is_the_registry_normalization_and_drops_a_default_port', () {
      expect(
        ServerRegistry.normalizedOrigin(
          Uri.parse('HTTPS://Home.Example.org:443/x?y#z'),
        ),
        Uri.parse(home),
      );
    });
  });

  group('read-only', () {
    test(
      'fetch_writes_nothing_and_leaves_servers_and_storage_identical',
      () async {
        final storage = CountingStorage();
        final registry = registryOn(
          _answering(() => reply(200, doc())),
          storage: storage,
        );
        await registry.fetchDiscovery(
          Uri.parse(home),
          isCurrent: () => true,
          storedNow: () => server(),
          abandoned: Completer<void>().future,
        );
        expect(storage.saves, 0);
        expect(registry.servers, isEmpty);
      },
    );

    test('fresh_metadata_does_not_short_circuit_the_fetch', () async {
      final wire = _answering(() => reply(200, doc()));
      await _fetch(wire, storedNow: () => server(fresh: true));
      expect(wire.sent, hasLength(1));
    });

    test('fetch_never_requests_openid_configuration', () async {
      final wire = _answering(() => reply(200, doc()));
      await _fetch(wire);
      expect(wire.sent.map((r) => r.url.path), ['/.well-known/stube']);
    });

    test('fetch_sends_no_authorization_header_and_no_cookie', () async {
      final wire = _answering(() => reply(200, doc()));
      await _fetch(wire);
      expect(wire.sent.single.headers.keys.map((k) => k.toLowerCase()), [
        'accept',
      ]);
    });
  });

  group('redirects', () {
    test('request_is_a_get_with_follow_redirects_false', () async {
      final wire = _answering(() => reply(200, doc()));
      await _fetch(wire);
      expect(wire.sent.single.method, 'GET');
      expect(wire.sent.single.followRedirects, isFalse);
    });

    test('any_3xx_fails_closed_and_makes_no_second_request', () async {
      for (final status in [301, 302, 303, 307, 308]) {
        final wire = _answering(() => reply(status, '', {'location': '/x'}));
        expect(
          await _fetch(wire),
          failed(_Reason.redirected),
          reason: '$status',
        );
        expect(wire.sent, hasLength(1));
      }
    });

    test('same_origin_or_unparsable_location_is_redirected', () async {
      for (final headers in [
        <String, String>{},
        {'location': '$home/.well-known/stube'},
        {'location': 'http://['},
      ]) {
        expect(
          await _fetch(_answering(() => reply(302, '', headers))),
          failed(_Reason.redirected),
          reason: '$headers',
        );
      }
    });

    test('cross_origin_location_is_server_identity_changed', () async {
      final result = await _fetch(
        _answering(() => reply(302, '', {'location': 'https://evil.example/'})),
      );
      expect(result, failed(_Reason.serverIdentityChanged));
    });
  });

  group('classification', () {
    test('timeout_connection_error_and_5xx_are_unreachable', () async {
      expect(
        await _fetch(Wire((_) async => throw http.ClientException('down'))),
        failed(_Reason.unreachable),
      );
      for (final status in [500, 502, 504]) {
        expect(
          await _fetch(_answering(() => reply(status))),
          failed(_Reason.unreachable),
          reason: '$status',
        );
      }
    });

    test('status_408_is_unreachable', () async {
      expect(
        await _fetch(_answering(() => reply(408))),
        failed(_Reason.unreachable),
      );
    });

    test('404_and_410_are_not_a_stube_document', () async {
      for (final status in [404, 410]) {
        expect(
          await _fetch(_answering(() => reply(status))),
          failed(_Reason.notAStubeDocument),
        );
      }
    });

    test('status_401_and_403_are_unexpected_status_and_are_never_resent_with_credentials', () async {
      for (final status in [401, 403]) {
        final wire = _answering(
          () => reply(status, '', {'www-authenticate': 'Bearer'}),
        );
        expect(await _fetch(wire), failed(_Reason.unexpectedStatus));
        expect(wire.sent, hasLength(1));
        expect(wire.sent.single.headers.containsKey('authorization'), isFalse);
      }
    });

    test(
      'status_400_405_406_413_415_422_and_other_4xx_are_unexpected_status',
      () async {
        for (final status in [400, 405, 406, 413, 415, 418, 422]) {
          expect(
            await _fetch(_answering(() => reply(status))),
            failed(_Reason.unexpectedStatus),
            reason: '$status',
          );
        }
      },
    );

    test('no_status_class_newly_offers_the_capability', () async {
      for (final status in [100, 301, 400, 401, 404, 408, 429, 500, 503]) {
        expect(
          await _fetch(
            _answering(() => reply(status, doc(extra: {'search': {}}))),
          ),
          isNot(isA<DiscoveryFetched>()),
          reason: '$status',
        );
      }
    });

    test('non_json_and_oversize_are_not_a_stube_document', () async {
      for (final body in ['nope', '[1]', '"x"', ' ' * (256 * 1024 + 1)]) {
        expect(
          await _fetch(_answering(() => reply(200, body))),
          failed(_Reason.notAStubeDocument),
        );
      }
    });

    test('the_256_kib_cap_counts_consumed_bytes_only', () async {
      final text = jsonEncode(doc());
      final exact = text + ' ' * (256 * 1024 - text.length);
      expect(
        await _fetch(_answering(() => reply(200, exact))),
        isA<DiscoveryFetched>(),
      );
      expect(
        await _fetch(_answering(() => reply(200, '$exact '))),
        failed(_Reason.notAStubeDocument),
      );
    });

    test(
      'status_429_and_503_set_retry_at_from_seconds_and_from_http_date',
      () async {
        for (final status in [429, 503]) {
          for (final value in ['120', 'Thu, 01 Jan 2026 00:02:00 GMT']) {
            expect(
              await _fetch(
                _answering(() => reply(status, '', {'retry-after': value})),
              ),
              failed(
                _Reason.rateLimited,
                retryAt: now.add(const Duration(minutes: 2)),
              ),
              reason: '$status $value',
            );
          }
        }
      },
    );

    test(
      'retry_after_is_capped_at_ten_minutes_and_garbage_sets_no_deadline',
      () async {
        expect(
          await _fetch(
            _answering(() => reply(429, '', {'retry-after': '99999'})),
          ),
          failed(
            _Reason.rateLimited,
            retryAt: now.add(const Duration(minutes: 10)),
          ),
        );
        for (final value in ['soon', '-5', '', '1.5']) {
          expect(
            await _fetch(
              _answering(() => reply(503, '', {'retry-after': value})),
            ),
            failed(_Reason.rateLimited),
            reason: value,
          );
        }
        expect(
          await _fetch(_answering(() => reply(429))),
          failed(_Reason.rateLimited),
        );
      },
    );

    test('an_all_digit_retry_after_of_any_length_is_delay_seconds_and_holds_min_of_it_and_the_ten_minute_cap', () async {
      const cap = Duration(minutes: 10);
      final cases = {
        '9223372036854': cap,
        '9223372036855': cap,
        '9' * 30: cap,
        '600': cap,
        '601': cap,
        '599': const Duration(seconds: 599),
        '0000000001': const Duration(seconds: 1),
        '0000000000000000000120': const Duration(minutes: 2),
      };
      for (final status in [429, 503]) {
        for (final MapEntry(key: value, value: hold) in cases.entries) {
          expect(
            await _fetch(
              _answering(() => reply(status, '', {'retry-after': value})),
            ),
            failed(_Reason.rateLimited, retryAt: now.add(hold)),
            reason: '$status $value',
          );
        }
      }
    });

    test('retry_after_accepts_the_obsolete_http_date_forms_with_the_two_digit_year_rule', () async {
      final cases = {
        'Thursday, 01-Jan-26 00:02:00 GMT': const Duration(minutes: 2),
        'Thu Jan  1 00:02:00 2026': const Duration(minutes: 2),
        'Saturday, 01-Jan-75 00:02:00 GMT': const Duration(minutes: 10),
        'Saturday, 01-Jan-77 00:02:00 GMT': Duration.zero,
      };
      for (final MapEntry(key: value, value: hold) in cases.entries) {
        expect(
          await _fetch(
            _answering(() => reply(429, '', {'retry-after': value})),
          ),
          failed(_Reason.rateLimited, retryAt: now.add(hold)),
          reason: value,
        );
      }
    });

    test('retry_after_rejects_an_invalid_date_before_it_creates_a_hold_and_accepts_a_leap_second', () async {
      for (final value in [
        'Thu, 01 Jan 2026 00:01:80 GMT',
        'Thu, 31 Feb 2026 00:02:00 GMT',
        'Thu, 01 Jan 2026 24:00:00 GMT',
        'Thu, 01 Jan 2026 00:60:00 GMT',
        'Thu, 00 Jan 2026 00:02:00 GMT',
        'Thursday, 01-Jan-26 00:01:80 GMT',
        'Thu Jan 32 00:02:00 2026',
      ]) {
        expect(
          await _fetch(
            _answering(() => reply(503, '', {'retry-after': value})),
          ),
          failed(_Reason.rateLimited),
          reason: value,
        );
      }
      expect(
        await _fetch(
          _answering(
            () => reply(503, '', {
              'retry-after': 'Thu, 01 Jan 2026 00:01:60 GMT',
            }),
          ),
        ),
        failed(
          _Reason.rateLimited,
          retryAt: now.add(const Duration(minutes: 2)),
        ),
      );
    });

    test('fetch_discovery_returns_retry_at_from_429_and_503_headers_and_null_otherwise', () async {
      for (final status in [404, 500, 401]) {
        final result = await _fetch(
          _answering(() => reply(status, '', {'retry-after': '30'})),
        );
        expect((result as DiscoveryFetchFailed).retryAt, isNull);
      }
    });
  });

  group('identity', () {
    Future<DiscoveryFetch> against(Server stored, Map<String, Object?> body) =>
        _fetch(_answering(() => reply(200, body)), storedNow: () => stored);

    test(
      'changed_public_url_is_server_identity_changed_and_storage_is_untouched',
      () async {
        final storage = CountingStorage();
        final result = await _fetch(
          _answering(() => reply(200, doc(publicUrl: 'https://other.example'))),
          storage: storage,
        );
        expect(result, failed(_Reason.serverIdentityChanged));
        expect(storage.saves, 0);
      },
    );

    test(
      'only_the_openid_link_changed_is_server_identity_changed_and_not_written',
      () async {
        final result = await _fetch(
          _answering(() => reply(200, doc(link: '$home/other-openid'))),
        );
        expect(result, failed(_Reason.serverIdentityChanged));
      },
    );

    test(
      'missing_or_cross_origin_openid_link_is_server_identity_changed',
      () async {
        for (final link in [
          null,
          'https://evil.example/.well-known/openid-configuration',
        ]) {
          expect(
            await _fetch(_answering(() => reply(200, doc(link: link)))),
            failed(_Reason.serverIdentityChanged),
            reason: '$link',
          );
        }
      },
    );

    test('missing_public_url_that_the_stored_document_had_is_server_identity_changed', () async {
      expect(
        await _fetch(_answering(() => reply(200, doc(publicUrl: null)))),
        failed(_Reason.serverIdentityChanged),
      );
    });

    test('host_and_scheme_case_are_equal', () async {
      expect(
        await against(server(), doc(publicUrl: 'HTTPS://HOME.Example.org')),
        isA<DiscoveryFetched>(),
      );
    });

    test('explicit_default_port_equals_none', () async {
      expect(
        await against(server(), doc(publicUrl: '$home:443')),
        isA<DiscoveryFetched>(),
      );
    });

    test('trailing_slash_on_public_url_is_equal', () async {
      expect(
        await against(server(), doc(publicUrl: '$home/')),
        isA<DiscoveryFetched>(),
      );
    });

    test('link_path_and_trailing_slash_are_compared_exactly', () async {
      expect(
        await against(server(), doc(link: '$link/')),
        failed(_Reason.serverIdentityChanged),
      );
      expect(
        await against(server(), doc(link: '$link?x=1')),
        failed(_Reason.serverIdentityChanged),
      );
    });

    test('an_older_server_without_public_url_stays_accepted', () async {
      expect(
        await against(server(body: doc(publicUrl: null)), doc(publicUrl: null)),
        isA<DiscoveryFetched>(),
      );
    });

    test('a_stored_origin_with_userinfo_sends_no_credentials_in_the_discovery_request', () async {
      final wire = _answering(() => reply(200, doc()));
      final result = await _fetch(
        wire,
        storedNow: () => server(origin: 'https://alex:secret@home.example.org'),
      );
      expect(result, isA<DiscoveryFetched>());
      final sent = wire.sent.single;
      expect(sent.url.userInfo, isEmpty);
      expect(sent.url.toString(), isNot(contains('secret')));
      expect(sent.url.toString(), 'https://home.example.org/.well-known/stube');
      expect(sent.headers.keys.map((k) => k.toLowerCase()), ['accept']);
    });

    test(
      'an_absent_openid_query_or_fragment_differs_from_an_empty_one',
      () async {
        for (final (stored, reply_, changed) in [
          ('$home/openid', '$home/openid?', true),
          ('$home/openid', '$home/openid#', true),
          ('$home/openid?', '$home/openid', true),
          ('$home/openid#', '$home/openid', true),
          ('$home/openid?', '$home/openid?', false),
          ('$home/openid#', '$home/openid#', false),
          ('$home/openid', '$home/openid', false),
        ]) {
          final result = await _fetch(
            _answering(() => reply(200, doc(link: reply_))),
            storedNow: () => server(body: doc(link: stored)),
          );
          expect(
            result,
            changed
                ? failed(_Reason.serverIdentityChanged)
                : isA<DiscoveryFetched>(),
            reason: '$stored -> $reply_',
          );
        }
      },
    );

    test('fetch_reads_the_stored_server_once_at_reply_time', () async {
      var reads = 0;
      final rewritten = server(body: doc(link: '$home/rewritten'));
      final result = await _fetch(
        _answering(() => reply(200, doc(link: '$home/rewritten'))),
        storedNow: () => ++reads == 1 ? server() : rewritten,
      );
      expect(result, isA<DiscoveryFetched>());
      expect(reads, 2);
    });

    test('a_missing_or_mismatched_stored_server_before_the_request_sends_nothing_and_fails_stored_server_changed', () async {
      for (final stored in [null, server(origin: 'https://other.example')]) {
        final wire = _answering(() => reply(200, doc()));
        expect(
          await _fetch(wire, storedNow: () => stored),
          failed(_Reason.storedServerChanged),
        );
        expect(wire.sent, isEmpty);
      }
    });

    test('a_missing_stored_server_at_reply_time_fails_stored_server_changed_with_no_retry_at', () async {
      var reads = 0;
      expect(
        await _fetch(
          _answering(() => reply(200, doc())),
          storedNow: () => ++reads == 1 ? server() : null,
        ),
        failed(_Reason.storedServerChanged),
      );
    });

    test('fetch_calls_is_current_after_the_headers_after_the_body_read_and_right_before_stored_now', () async {
      final log = <String>[];
      final wire = Wire(
        (_) async => http.StreamedResponse(
          Stream.value(utf8.encode(jsonEncode(doc()))).map((c) {
            log.add('chunk');
            return c;
          }),
          200,
        ),
      );
      await _fetch(
        wire,
        isCurrent: () {
          log.add('current');
          return true;
        },
        storedNow: () {
          log.add('stored');
          return server();
        },
      );
      // The second `current` is the per-event guard on the one chunk; the others are the checks
      // after the headers, after the body read and right before the reply-time read.
      expect(log, [
        'stored',
        'current',
        'chunk',
        'current',
        'current',
        'current',
        'stored',
      ]);
    });

    test('a_superseded_reply_returns_superseded_with_retry_after_and_never_calls_stored_now', () async {
      var reads = 0;
      var current = true;
      final result = await _fetch(
        _answering(() {
          current = false;
          return reply(429, '', {'retry-after': '30'});
        }),
        isCurrent: () => current,
        storedNow: () => ++reads > 0 ? server() : null,
      );
      expect(result, superseded(now.add(const Duration(seconds: 30))));
      expect(reads, 1);
    });

    test('a_current_rounds_body_read_that_completes_after_is_current_turns_false_returns_superseded_and_never_calls_stored_now', () async {
      var reads = 0;
      var current = true;
      final body = Stream.value(utf8.encode(jsonEncode(doc()))).map((c) {
        current = false;
        return c;
      });
      final result = await _fetch(
        Wire((_) async => http.StreamedResponse(body, 200)),
        isCurrent: () => current,
        storedNow: () => ++reads > 0 ? server() : null,
      );
      expect(result, superseded());
      expect(reads, 1);
    });
  });

  group('deadline and abandonment', () {
    Future<http.StreamedResponse> never(http.BaseRequest _) =>
        Completer<http.StreamedResponse>().future;

    test('fetch_discovery_sends_an_abortable_request_and_aborts_it_at_the_deadline_without_ever_closing_the_shared_client', () {
      fakeAsync((async) {
        final wire = Wire(never);
        DiscoveryFetch? result;
        _fetch(wire).then((r) => result = r);
        async.elapse(const Duration(milliseconds: 14999));
        expect(wire.aborts, 0);
        async.elapse(const Duration(milliseconds: 2));
        expect(result, failed(_Reason.unreachable));
        expect(wire.aborts, 1);
        expect(wire.closes, 0);
        expect(wire.sent.single, isA<http.Abortable>());
      });
    });

    test('fetch_discovery_never_passes_abandoned_to_the_transport_settles_once_and_cancels_its_deadline_timer', () {
      fakeAsync((async) {
        final wire = Wire((_) async => reply(200, doc()));
        final abandoned = Completer<void>();
        var settled = 0;
        _fetch(wire, abandoned: abandoned.future).then((_) => settled++);
        async.flushMicrotasks();
        abandoned.complete();
        async.flushMicrotasks();
        expect(settled, 1);
        expect(async.pendingTimers, isEmpty);
        final pending = Wire(never);
        final late = Completer<void>();
        _fetch(pending, abandoned: late.future);
        late.complete();
        async.flushMicrotasks();
        expect(pending.aborts, 0);
      });
    });

    test('fetch_discovery_ends_every_non_2xx_status_at_its_headers_reads_no_body_cancels_it_and_fires_its_own_abort_and_only_a_2xx_streams', () {
      fakeAsync((async) {
        for (final status in [
          429,
          503,
          404,
          410,
          401,
          403,
          408,
          500,
          502,
          302,
        ]) {
          final body = Body();
          final wire = Wire(
            (_) async => http.StreamedResponse(body.stream, status),
          );
          DiscoveryFetch? result;
          _fetch(wire).then((r) => result = r);
          async.flushMicrotasks();
          expect(result, isA<DiscoveryFetchFailed>(), reason: '$status');
          expect(body.listens, 0, reason: '$status');
          expect(wire.aborts, 1, reason: '$status');
          expect(async.pendingTimers, isEmpty);
        }
        final body = Body();
        unawaited(
          _fetch(Wire((_) async => http.StreamedResponse(body.stream, 200))),
        );
        async.flushMicrotasks();
        expect(body.hasListener, isTrue);
      });
    });

    test('fetch_discovery_200_headers_at_10_s_then_a_stalled_body_is_not_complete_at_14_999_s_and_failed_unreachable_by_15_001_s_and_a_later_chunk_is_never_applied', () {
      fakeAsync((async) {
        final body = Body();
        final wire = Wire(
          (_) => Future.delayed(
            const Duration(seconds: 10),
            () => http.StreamedResponse(body.stream, 200),
          ),
        );
        DiscoveryFetch? result;
        _fetch(wire).then((r) => result = r);
        async.elapse(const Duration(milliseconds: 14999));
        expect(result, isNull);
        expect(async.pendingTimers, hasLength(1));
        async.elapse(const Duration(milliseconds: 2));
        expect(result, failed(_Reason.unreachable));
        body.add(utf8.encode(jsonEncode(doc())));
        async.flushMicrotasks();
        expect(result, failed(_Reason.unreachable));
      });
    });

    test('fetch_discovery_cancels_the_stream_subscription_on_timeout_and_leaves_none_open', () {
      fakeAsync((async) {
        final body = Body();
        _fetch(Wire((_) async => http.StreamedResponse(body.stream, 200)));
        async.flushMicrotasks();
        expect(body.hasListener, isTrue);
        async.elapse(const Duration(seconds: 16));
        expect(body.hasListener, isFalse);
      });
    });

    test('fetch_discovery_abandoned_at_5_s_fires_no_transport_abort_reads_429_headers_at_10_s_resolves_superseded_with_retry_at_reads_no_body_then_aborts', () {
      fakeAsync((async) {
        final body = Body();
        final wire = Wire(
          (_) => Future.delayed(
            const Duration(seconds: 10),
            () => http.StreamedResponse(
              body.stream,
              429,
              headers: {'retry-after': '30'},
            ),
          ),
        );
        final abandoned = Completer<void>();
        DiscoveryFetch? result;
        _fetch(wire, abandoned: abandoned.future).then((r) => result = r);
        async.elapse(const Duration(seconds: 5));
        abandoned.complete();
        async.flushMicrotasks();
        expect(wire.aborts, 0);
        expect(result, isNull);
        async.elapse(const Duration(seconds: 5));
        expect(result, superseded(now.add(const Duration(seconds: 30))));
        expect(body.listens, 0);
        expect(wire.aborts, 1);
        expect(async.pendingTimers, isEmpty);
      });
    });

    test('fetch_discovery_abandoned_at_5_s_with_200_or_404_headers_at_10_s_resolves_superseded_null_reads_no_body_then_aborts', () {
      fakeAsync((async) {
        for (final status in [200, 404]) {
          final body = Body();
          final wire = Wire(
            (_) => Future.delayed(
              const Duration(seconds: 10),
              () => http.StreamedResponse(body.stream, status),
            ),
          );
          final abandoned = Completer<void>();
          DiscoveryFetch? result;
          _fetch(wire, abandoned: abandoned.future).then((r) => result = r);
          async.elapse(const Duration(seconds: 5));
          abandoned.complete();
          async.elapse(const Duration(seconds: 5));
          expect(result, superseded(), reason: '$status');
          expect(body.listens, 0);
          expect(wire.aborts, 1);
        }
      });
    });

    test('fetch_discovery_abandoned_at_5_s_with_no_headers_resolves_superseded_null_and_aborts_at_15_s_receiving_nothing', () {
      fakeAsync((async) {
        final wire = Wire(never);
        final abandoned = Completer<void>();
        DiscoveryFetch? result;
        _fetch(wire, abandoned: abandoned.future).then((r) => result = r);
        async.elapse(const Duration(seconds: 5));
        abandoned.complete();
        async.elapse(const Duration(milliseconds: 9999));
        expect(result, isNull);
        expect(wire.aborts, 0);
        async.elapse(const Duration(milliseconds: 2));
        expect(result, superseded());
        expect(wire.aborts, 1);
      });
    });

    test('fetch_discovery_not_abandoned_resolves_failed_unreachable_and_aborts_at_15_s', () {
      fakeAsync((async) {
        final wire = PendingWire();
        final results = <DiscoveryFetch>[];
        _fetch(wire).then(results.add);
        async.elapse(const Duration(seconds: 15));
        expect(results, [failed(_Reason.unreachable)]);
        expect(wire.aborts, 1);
        expect(async.pendingTimers, isEmpty);
      });
    });

    test('a_send_error_delivered_after_settlement_raises_no_uncaught_error_in_a_guarded_zone', () {
      for (final abandonIt in [false, true]) {
        fakeAsync((async) {
          final errors = <Object>[];
          final results = <DiscoveryFetch>[];
          final wire = PendingWire();
          runZonedGuarded(() {
            final abandoned = Completer<void>();
            _fetch(wire, abandoned: abandoned.future).then(results.add);
            if (abandonIt) abandoned.complete();
            async.elapse(const Duration(seconds: 15));
            wire.sends.single.completeError(http.ClientException('late'));
            async.flushMicrotasks();
          }, (error, _) => errors.add(error));
          expect(results, [
            abandonIt ? superseded() : failed(_Reason.unreachable),
          ]);
          expect(errors, isEmpty, reason: 'abandoned: $abandonIt');
        });
      }
    });

    test('headers_delivered_after_the_deadline_change_nothing_and_a_late_200_body_is_never_subscribed_to', () {
      for (final (status, headers) in [
        (429, {'retry-after': '30'}),
        (200, <String, String>{}),
      ]) {
        fakeAsync((async) {
          final wire = PendingWire();
          final body = Body();
          final results = <DiscoveryFetch>[];
          _fetch(wire).then(results.add);
          async.elapse(const Duration(seconds: 15));
          wire.sends.single.complete(
            http.StreamedResponse(body.stream, status, headers: headers),
          );
          async.flushMicrotasks();
          expect(results, [failed(_Reason.unreachable)], reason: '$status');
          expect(body.listens, 0, reason: '$status');
          expect(wire.aborts, 1);
        });
      }
    });

    test('fetch_discovery_resolves_superseded_once_when_its_own_abort_makes_the_stream_emit_request_aborted_exception_never_failed_never_thrown_never_awaiting_on_done', () {
      fakeAsync((async) {
        final body = Body();
        final wire = Wire((request) async {
          unawaited(
            (request as http.Abortable).abortTrigger!.then(
              (_) => body.addError(http.RequestAbortedException(request.url)),
            ),
          );
          return http.StreamedResponse(body.stream, 200);
        });
        final abandoned = Completer<void>();
        final results = <DiscoveryFetch>[];
        _fetch(wire, abandoned: abandoned.future).then(results.add);
        async.flushMicrotasks();
        abandoned.complete();
        async.flushMicrotasks();
        expect(results, [superseded()]);
        expect(wire.aborts, 1);
      });
    });

    test('a_failing_subscription_cleanup_after_settlement_raises_no_uncaught_error', () {
      fakeAsync((async) {
        final errors = <Object>[];
        final results = <DiscoveryFetch>[];
        final body = Body(failCancel: true);
        runZonedGuarded(() {
          _fetch(Wire((_) async => http.StreamedResponse(body.stream, 200)))
              .then(results.add);
          async.elapse(const Duration(seconds: 16));
        }, (error, _) => errors.add(error));
        async.flushMicrotasks();
        expect(results, [failed(_Reason.unreachable)]);
        expect(errors, isEmpty);
      });
    });

    test('a_stream_or_send_error_when_the_round_is_no_longer_current_is_superseded_not_unreachable', () {
      fakeAsync((async) {
        var current = true;
        final body = Body();
        final results = <DiscoveryFetch>[];
        _fetch(
          Wire((_) async => http.StreamedResponse(body.stream, 200)),
          isCurrent: () => current,
        ).then(results.add);
        async.flushMicrotasks();
        current = false;
        body.addError(http.ClientException('reset'));
        async.flushMicrotasks();
        expect(results, [superseded()], reason: 'stream error');
      });
      fakeAsync((async) {
        var current = true;
        final results = <DiscoveryFetch>[];
        _fetch(
          Wire((_) async {
            current = false;
            throw http.ClientException('refused');
          }),
          isCurrent: () => current,
        ).then(results.add);
        async.flushMicrotasks();
        expect(results, [superseded()], reason: 'send error');
      });
    });

    test(
      'a_synchronous_send_failure_is_a_failed_fetch_and_cancels_the_deadline',
      () {
        fakeAsync((async) {
          Object? thrown;
          DiscoveryFetch? result;
          try {
            _fetch(ThrowingWire()).then((r) => result = r);
          } on http.ClientException catch (error) {
            thrown = error;
          }
          async.flushMicrotasks();
          expect(
            thrown,
            isNull,
            reason: 'the failure must be a result, not a throw',
          );
          expect(result, failed(_Reason.unreachable));
          expect(async.pendingTimers, isEmpty);
        });
      },
    );

    test('a_chunk_queued_before_the_abandon_listener_runs_is_dropped_by_the_per_event_guard', () {
      fakeAsync((async) {
        var reads = 0;
        var current = true;
        final body = Body(sync: true);
        final abandoned = Completer<void>();
        final results = <DiscoveryFetch>[];
        _fetch(
          Wire((_) async => http.StreamedResponse(body.stream, 200)),
          isCurrent: () => current,
          storedNow: () => ++reads > 0 ? server() : null,
          abandoned: abandoned.future,
        ).then(results.add);
        async.flushMicrotasks();
        current = false;
        abandoned.complete();
        body.add(List.filled(300 * 1024, 32));
        async.flushMicrotasks();
        expect(results, [superseded()]);
        expect(reads, 1);
      });
    });

    test('fetch_discovery_resolves_superseded_null_cancels_a_streaming_200_without_awaiting_on_done_then_aborts_when_abandoned_after_headers_and_consumes_no_further_chunk', () {
      fakeAsync((async) {
        final body = Body();
        final wire = Wire((_) async => http.StreamedResponse(body.stream, 200));
        final abandoned = Completer<void>();
        final results = <DiscoveryFetch>[];
        _fetch(wire, abandoned: abandoned.future).then(results.add);
        async.flushMicrotasks();
        abandoned.complete();
        async.flushMicrotasks();
        expect(results, [superseded()]);
        expect(body.hasListener, isFalse);
        expect(wire.aborts, 1);
        body.add(utf8.encode(jsonEncode(doc())));
        async.flushMicrotasks();
        expect(results, hasLength(1));
      });
    });
  });
}
