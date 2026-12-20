// The library lookup the app builds for one session: the SDK's session-bound sender under the
// guard, so no request leaves once the run no longer holds, whatever is awaited on the way.

import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:photos/import/library_adapters.dart';
import 'package:photos/import/remote_access.dart';
import 'package:stube_core/stube_core.dart' show AccountSession;

import 'composition_support.dart';
import 'library_wire_support.dart';

void main() {
  late CompositionWire wire;
  late AccountSession session;
  late Directory dir;
  var asks = 0;
  var asksAtDispatch = 0;
  var deferred = false;
  var stale = false;
  int? staleFrom;
  var refreshes = 0;
  Completer<void>? cancel;

  bool isCurrent() {
    asks++;
    final from = staleFrom;
    if (from != null && asks >= from) {
      if (!deferred) return false;
      // The move comes one turn after the ask, as a move elsewhere does.
      scheduleMicrotask(() => stale = true);
    }
    return !stale;
  }

  HttpLibraryLookup lookup() => HttpLibraryLookup.forSession(
    session,
    httpClient: wire,
    isCurrent: isCurrent,
    onAuthenticationFailure: (_) async {},
    cancel: cancel?.future,
    timeout: const Duration(seconds: 5),
  );

  Future<void> open({String token = compToken}) async {
    (session, dir) = await compSession((_) async {
      refreshes++;
      return http.Response(
        jsonEncode({
          'access_token': compRefreshed,
          'refresh_token': 'comp-rotated',
          'expires_in': 3600,
        }),
        200,
      );
    }, token: token);
  }

  List<Req> lookups() => wire.where('POST', LibraryWire.lookupPath);

  setUp(() async {
    wire = CompositionWire();
    asks = 0;
    asksAtDispatch = 0;
    deferred = false;
    stale = false;
    wire.onDispatch = (_) => asksAtDispatch = asks;
    staleFrom = null;
    refreshes = 0;
    cancel = null;
    await open();
  });
  tearDown(() => dir.delete(recursive: true));

  test(
    'a_lookup_goes_out_once_with_the_sessions_token_and_its_answer_is_used',
    () async {
      wire.library.library[hashN(1)] = assetN(1);

      final found = await lookup().lookup([hashN(1), hashN(2)]);

      expect(found, {hashN(1): assetN(1)});
      expect(lookups(), hasLength(1));
      expect(lookups().single.auth, isTrue);
      expect(wire.log, hasLength(1));
    },
  );

  test('a_401_is_one_request_and_a_refresh_not_a_second_request', () async {
    wire.reply = (r, n) => FilesWireProblem.unauthenticated();

    await expectLater(
      lookup().lookup([hashN(1)]),
      throwsA(
        isA<RemoteFailure>().having(
          (f) => f.kind,
          'kind',
          RemoteFailureKind.unauthenticated,
        ),
      ),
    );

    expect(lookups(), hasLength(1));
    expect(refreshes, 1);
  });

  for (final token in ['', ' ', ' padded ']) {
    test('a_blank_token_sends_nothing_${token.codeUnits}', () async {
      await dir.delete(recursive: true);
      await open(token: token);

      await expectLater(
        lookup().lookup([hashN(1)]),
        throwsA(isA<RemoteFailure>()),
      );

      expect(wire.log, isEmpty);
    });
  }

  // However many times the run is asked before the request is dispatched, a run that stops
  // being current at any one of them sends nothing; stopping at the first ask after the
  // dispatch leaves the one request that was already out.
  test(
    'the_run_is_asked_again_up_to_the_dispatch_and_nothing_leaves_after_a_no',
    () async {
      final before = lookup().lookup([hashN(1)]);
      await before;
      final beforeDispatch = asksAtDispatch;
      expect(
        beforeDispatch,
        greaterThanOrEqualTo(3),
        reason: 'ask, settle, ask, guard',
      );

      for (var k = 1; k <= beforeDispatch; k++) {
        wire.log.clear();
        asks = 0;
        staleFrom = k;
        await expectLater(
          lookup().lookup([hashN(1)]),
          throwsA(isA<RemoteFailure>()),
          reason: 'stale from ask $k',
        );
        expect(wire.log, isEmpty, reason: 'stale from ask $k');
      }

      wire.log.clear();
      asks = 0;
      staleFrom = beforeDispatch + 1;
      await expectLater(
        lookup().lookup([hashN(1)]),
        throwsA(isA<RemoteFailure>()),
      );
      expect(
        lookups(),
        hasLength(1),
        reason: 'the answer is the one discarded',
      );
    },
  );

  // The asks of one lookup before its request leaves: the lookup's two looks, the sender's token
  // reads and the guard's last look. A move that comes after the token was read is the guard's to see.
  test('a_move_after_the_token_was_read_is_seen_by_the_guard', () async {
    await lookup().lookup([hashN(1)]);
    expect(asksAtDispatch, 5);

    deferred = true;
    for (var k = 1; k < asksAtDispatch; k++) {
      wire.log.clear();
      asks = 0;
      stale = false;
      staleFrom = k;
      await expectLater(
        lookup().lookup([hashN(1)]),
        throwsA(isA<RemoteFailure>()),
        reason: 'a move after ask $k',
      );
      expect(wire.log, isEmpty, reason: 'a move after ask $k');
    }
  });

  test('a_cancel_at_any_ask_before_the_dispatch_sends_nothing', () async {
    await lookup().lookup([hashN(1)]);
    final beforeDispatch = asksAtDispatch;

    // A cancel that completes inside the very last ask is seen one turn later, after the
    // request left (and aborted): the guard's own limit, as for every guarded adapter.
    for (var k = 1; k < beforeDispatch; k++) {
      wire.log.clear();
      asks = 0;
      cancel = Completer<void>();
      staleFrom = null;
      final cancelAt = k;
      final lookupOf = HttpLibraryLookup.forSession(
        session,
        httpClient: wire,
        isCurrent: () {
          if (++asks == cancelAt) cancel!.complete();
          return true;
        },
        onAuthenticationFailure: (_) async {},
        cancel: cancel!.future,
      );

      await expectLater(
        lookupOf.lookup([hashN(1)]),
        throwsA(isA<RemoteFailure>()),
        reason: 'cancelled at ask $k',
      );
      expect(wire.log, isEmpty, reason: 'cancelled at ask $k');
    }
  });
}

/// A `401 unauthenticated` answer.
abstract final class FilesWireProblem {
  static http.Response unauthenticated() => http.Response(
    jsonEncode({
      'type': 'urn:stube:problem:unauthenticated',
      'title': 'Title',
      'status': 401,
    }),
    401,
    headers: {'content-type': 'application/problem+json'},
  );
}
