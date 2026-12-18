import 'dart:async';
import 'dart:convert';
import 'dart:math';

import 'package:http/http.dart' as http;
import 'package:stube_core/stube_core.dart';
import 'package:test/test.dart';

import 'support/event_session.dart';
import 'support/fake_sse_client.dart';
import 'support/manual_timers.dart';

String _state(
  String id,
  Map<String, String> collections, {
  String? household,
}) =>
    'event: state\nid: $id\ndata: ${jsonEncode({
      '@type': 'StateChange',
      'changed': {household ?? eventHousehold: collections},
    })}\n\n';

String _reset(String id, {String reason = 'too-far-behind'}) =>
    'event: reset\nid: $id\ndata: {"@type":"Reset","reason":"$reason"}\n\n';

const _reauth = 'event: reauth\ndata: {"@type":"Reauth"}\n\n';

class _Rig {
  _Rig._(this.account, this.client, this.timers);

  final EventSession account;
  final FakeSseClient client;
  final ManualTimers timers;
  final changes = <String>[];
  final resets = <String>[];
  final errors = <Object>[];
  var current = true;
  Future<void> Function(String reason)? onResetOverride;
  late EventStream stream;

  static Future<_Rig> open({
    String? lastEventId,
    Uri? endpoint,
    EventSession? account,
    EventStreamTiming timing = const EventStreamTiming(
      initialBackoff: Duration(seconds: 1),
      maxBackoff: Duration(seconds: 8),
      idleTimeout: Duration(seconds: 60),
      jitter: 0,
    ),
  }) async {
    final rig = _Rig._(
      account ?? await EventSession.open(),
      FakeSseClient(),
      ManualTimers(),
    );
    rig.stream = EventStream(
      session: rig.account.session,
      scope: rig.account.scope,
      httpClient: rig.client,
      isCurrent: () => rig.current,
      onStateChange: (collection, state) async =>
          rig.changes.add('$collection=$state'),
      onReset: (reason) async {
        rig.resets.add(reason);
        await rig.onResetOverride?.call(reason);
      },
      onError: (error, _) => rig.errors.add(error),
      lastEventId: lastEventId,
      endpoint: endpoint,
      timing: timing,
      timer: rig.timers.call,
      random: Random(1),
    );
    return rig;
  }

  Future<void> settle() => pumpEventQueue();

  /// Waits, in real time, for [condition]: a token refresh takes the account lock on disk.
  Future<void> until(bool Function() condition) async {
    for (var i = 0; i < 500 && !condition(); i++) {
      await Future<void>.delayed(const Duration(milliseconds: 10));
    }
    expect(condition(), isTrue, reason: 'condition never held');
  }

  Future<void> dispose() async {
    await stream.stop();
    await account.dispose();
  }
}

void main() {
  late _Rig rig;

  tearDown(() async => rig.dispose());

  test('state_event_triggers_changes_for_collection', () async {
    rig = await _Rig.open();
    final live = rig.client.queue(FakeReply.stream());
    rig.stream.start();
    await rig.settle();

    final request = rig.client.requests.single;
    expect(request.method, 'GET');
    expect(request.url.toString(), 'https://events.example.test/api/v1/events');
    expect(request.headers['accept'], 'text/event-stream');
    expect(request.headers['authorization'], 'Bearer ${EventSession.token(0)}');
    expect(request.headers.containsKey('last-event-id'), isFalse);
    expect(rig.stream.status, EventStreamStatus.live);

    live.send('retry: 5000\n\n');
    live.send(
      _state('4713', {'files/file': 's:812', 'files/folder': 's:90'}) +
          _state('4714', {
            'photos/asset': 's:1',
          }, household: 'stube:core:household:other'),
    );
    await rig.settle();
    expect(rig.changes, ['files/file=s:812', 'files/folder=s:90']);
    expect(rig.stream.lastEventId, '4714');
  });

  test('state_event_for_the_bare_household_uuid_is_ours', () async {
    rig = await _Rig.open();
    final live = rig.client.queue(FakeReply.stream());
    rig.stream.start();
    await rig.settle();
    live.send(_state('1', {'files/file': 's:1'}, household: '0190a'));
    await rig.settle();
    expect(rig.changes, ['files/file=s:1']);
  });

  test('reset_triggers_full_resync_and_keeps_reset_id', () async {
    rig = await _Rig.open(lastEventId: '12');
    final first = rig.client.queue(FakeReply.stream());
    final second = rig.client.queue(FakeReply.stream());
    rig.stream.start();
    await rig.settle();
    expect(rig.client.header(0, 'last-event-id'), '12');

    first.send(_reset('9120'));
    await rig.settle();
    expect(rig.resets, ['too-far-behind']);
    expect(rig.stream.lastEventId, '9120');

    await first.close();
    await rig.timers.advance(const Duration(seconds: 1));
    expect(rig.client.header(1, 'last-event-id'), '9120');
    second.send(_state('9121', {'files/file': 's:2'}));
    await rig.settle();
    expect(rig.resets, hasLength(1));
    expect(rig.changes, ['files/file=s:2']);
  });

  test('reconnect_sends_last_event_id', () async {
    rig = await _Rig.open();
    final first = rig.client.queue(FakeReply.stream());
    rig.client.queue(FakeReply.stream());
    rig.stream.start();
    await rig.settle();
    first.send('retry: 2000\n\n${_state('4713', {'files/file': 's:1'})}');
    await rig.settle();
    await first.close();
    await rig.settle();

    expect(rig.stream.status, EventStreamStatus.reconnecting);
    await rig.timers.advance(const Duration(milliseconds: 1999));
    expect(rig.client.requests, hasLength(1));
    await rig.timers.advance(const Duration(milliseconds: 1));
    expect(rig.client.requests, hasLength(2));
    expect(rig.client.header(1, 'last-event-id'), '4713');
    expect(
      rig.client.header(1, 'authorization'),
      'Bearer ${EventSession.token(0)}',
    );
  });

  test(
    'reconnect_backoff_doubles_up_to_the_cap_and_resets_after_an_event',
    () async {
      rig = await _Rig.open();
      for (var i = 0; i < 6; i++) {
        rig.client.queue(FakeReply.status(503));
      }
      final healthy = rig.client.queue(FakeReply.stream());
      rig.client.queue(FakeReply.status(503));
      rig.stream.start();
      await rig.settle();
      final waits = <int>[];
      for (var i = 1; i <= 6; i++) {
        final before = rig.client.requests.length;
        var waited = 0;
        while (rig.client.requests.length == before) {
          await rig.timers.advance(const Duration(milliseconds: 500));
          waited += 500;
        }
        waits.add(waited);
      }
      expect(waits, [1000, 2000, 4000, 8000, 8000, 8000]);

      healthy.send(_state('1', {'files/file': 's:1'}));
      await rig.settle();
      await healthy.close();
      await rig.settle();
      await rig.timers.advance(const Duration(seconds: 1));
      expect(rig.client.requests, hasLength(8));
    },
  );

  test('reauth_refreshes_token_before_reconnect', () async {
    rig = await _Rig.open();
    final first = rig.client.queue(FakeReply.stream());
    rig.client.queue(FakeReply.stream());
    rig.stream.start();
    await rig.settle();
    first.send(_state('7', {'files/file': 's:1'}) + _reauth);
    await rig.until(() => rig.client.requests.length == 2);

    expect(rig.account.refreshes, 1);
    expect(
      rig.client.header(0, 'authorization'),
      'Bearer ${EventSession.token(0)}',
    );
    expect(
      rig.client.header(1, 'authorization'),
      'Bearer ${EventSession.token(1)}',
    );
    expect(rig.client.header(1, 'last-event-id'), '7');
    expect(rig.stream.status, EventStreamStatus.live);
  });

  test('reauth_whose_refresh_is_refused_ends_in_sign_in_required', () async {
    final account = await EventSession.open(
      refresh: (_) => http.Response('{"error":"invalid_grant"}', 400),
    );
    rig = await _Rig.open(account: account);
    final first = rig.client.queue(FakeReply.stream());
    rig.stream.start();
    await rig.settle();
    first.send(_reauth);
    await rig.until(
      () => rig.stream.status == EventStreamStatus.signInRequired,
    );
    await rig.timers.advance(const Duration(minutes: 5));
    expect(rig.client.requests, hasLength(1));
  });

  test('a_401_refreshes_once_and_a_second_401_needs_sign_in', () async {
    rig = await _Rig.open();
    rig.client
      ..queue(FakeReply.status(401))
      ..queue(FakeReply.status(401));
    rig.stream.start();
    await rig.until(
      () => rig.stream.status == EventStreamStatus.signInRequired,
    );
    await rig.timers.advance(const Duration(minutes: 5));
    expect(rig.account.refreshes, 1);
    expect(rig.client.requests, hasLength(2));
    expect(
      rig.client.header(1, 'authorization'),
      'Bearer ${EventSession.token(1)}',
    );
    expect(rig.stream.status, EventStreamStatus.signInRequired);
  });

  test('a_403_is_denied_and_never_retried', () async {
    rig = await _Rig.open();
    rig.client.queue(FakeReply.status(403));
    rig.stream.start();
    await rig.settle();
    await rig.timers.advance(const Duration(minutes: 5));
    expect(rig.stream.status, EventStreamStatus.denied);
    expect(rig.client.requests, hasLength(1));
  });

  test('jitter_never_shortens_retry_after', () async {
    rig = await _Rig.open(timing: const EventStreamTiming());
    rig.client
      ..queue(FakeReply.status(429, headers: {'retry-after': '10'}))
      ..queue(FakeReply.stream());
    rig.stream.start();
    await rig.settle();
    await rig.timers.advance(const Duration(milliseconds: 9999));
    expect(rig.client.requests, hasLength(1));
    await rig.timers.advance(const Duration(milliseconds: 1));
    expect(rig.client.requests, hasLength(2));
  });

  test('large_retry_hint_stays_capped_across_reconnects', () async {
    rig = await _Rig.open();
    final first = rig.client.queue(FakeReply.stream());
    rig.client
      ..queue(FakeReply.status(500))
      ..queue(FakeReply.stream());
    rig.stream.start();
    await rig.settle();
    first.send('retry: 9223372036854775\n\n');
    await first.close();
    await rig.settle();
    await rig.timers.advance(const Duration(seconds: 8));
    expect(rig.client.requests, hasLength(2));
    await rig.timers.advance(const Duration(seconds: 8));
    expect(rig.client.requests, hasLength(3));
  });

  test('a_429_waits_for_retry_after_within_the_cap', () async {
    rig = await _Rig.open();
    rig.client
      ..queue(FakeReply.status(429, headers: {'retry-after': '6'}))
      ..queue(FakeReply.status(429, headers: {'retry-after': '600'}))
      ..queue(FakeReply.stream());
    rig.stream.start();
    await rig.settle();
    await rig.timers.advance(const Duration(milliseconds: 5999));
    expect(rig.client.requests, hasLength(1));
    await rig.timers.advance(const Duration(milliseconds: 1));
    expect(rig.client.requests, hasLength(2));
    await rig.timers.advance(const Duration(seconds: 8));
    expect(rig.client.requests, hasLength(3));
  });

  test(
    'a_redirect_is_never_followed_and_the_token_goes_nowhere_else',
    () async {
      rig = await _Rig.open();
      rig.client.queue(
        FakeReply.status(
          302,
          headers: {'location': 'https://evil.example/events'},
        ),
      );
      rig.stream.start();
      await rig.settle();
      await rig.timers.advance(const Duration(minutes: 5));
      expect(rig.client.requests, hasLength(1));
      expect(rig.client.requests.single.followRedirects, isFalse);
      expect(rig.stream.status, EventStreamStatus.unavailable);
    },
  );

  test('an_endpoint_on_another_origin_is_refused', () async {
    final account = await EventSession.open();
    expect(
      () => EventStream(
        session: account.session,
        scope: account.scope,
        httpClient: FakeSseClient(),
        isCurrent: () => true,
        onStateChange: (_, _) async {},
        onReset: (_) async {},
        endpoint: Uri.parse('https://evil.example/api/v1/events'),
      ),
      throwsArgumentError,
    );
    await account.dispose();
    rig = await _Rig.open();
  });

  test('stale_session_sends_nothing_and_delivers_nothing', () async {
    rig = await _Rig.open();
    rig.current = false;
    rig.stream.start();
    await rig.settle();
    expect(rig.client.requests, isEmpty);
    expect(rig.stream.status, EventStreamStatus.stale);
    await rig.dispose();

    rig = await _Rig.open();
    final live = rig.client.queue(FakeReply.stream());
    rig.stream.start();
    await rig.settle();
    rig.current = false;
    live.send(_state('1', {'files/file': 's:1'}) + _reset('2'));
    await rig.settle();
    await rig.timers.advance(const Duration(minutes: 5));
    expect(rig.changes, isEmpty);
    expect(rig.resets, isEmpty);
    expect(live.cancelled, isTrue);
    expect(rig.client.requests, hasLength(1));
    expect(rig.stream.status, EventStreamStatus.stale);
  });

  test('a_household_switch_ends_the_stream_before_it_reconnects', () async {
    rig = await _Rig.open();
    final live = rig.client.queue(FakeReply.stream());
    rig.stream.start();
    await rig.settle();
    await rig.account.session.tokens.switchHousehold(
      'stube:core:household:other',
    );
    live.send(_reauth);
    await rig.settle();
    await rig.timers.advance(const Duration(minutes: 5));
    expect(rig.client.requests, hasLength(1));
    expect(rig.stream.status, EventStreamStatus.stale);
  });

  test(
    'a_failing_handler_reconnects_from_the_event_it_did_not_finish',
    () async {
      rig = await _Rig.open(lastEventId: '5');
      final first = rig.client.queue(FakeReply.stream());
      rig.client.queue(FakeReply.stream());
      rig.onResetOverride = (_) async => throw StateError('resync failed');
      rig.stream.start();
      await rig.settle();
      first.send(_reset('9'));
      await rig.settle();
      expect(rig.errors.single, isA<StateError>());
      expect(rig.stream.lastEventId, '5');
      await rig.timers.advance(const Duration(seconds: 1));
      expect(rig.client.header(1, 'last-event-id'), '5');
    },
  );

  test('a_silent_connection_is_dropped_and_reopened', () async {
    rig = await _Rig.open();
    final first = rig.client.queue(FakeReply.stream());
    rig.client.queue(FakeReply.stream());
    rig.stream.start();
    await rig.settle();
    await rig.timers.advance(const Duration(seconds: 59));
    first.send(': hb\n\n');
    await rig.settle();
    await rig.timers.advance(const Duration(seconds: 59));
    expect(rig.client.requests, hasLength(1));
    await rig.timers.advance(const Duration(seconds: 1));
    expect(first.cancelled, isTrue);
    await rig.timers.advance(const Duration(seconds: 1));
    expect(rig.client.requests, hasLength(2));
  });

  test('a_zero_retry_hint_does_not_make_reconnects_instant', () async {
    rig = await _Rig.open();
    final first = rig.client.queue(FakeReply.stream());
    rig.client.queue(FakeReply.stream());
    rig.stream.start();
    await rig.settle();
    first.send('retry: 0\n\n');
    await first.close();
    await rig.settle();
    expect(rig.client.requests, hasLength(1));
    await rig.timers.advance(const Duration(seconds: 1));
    expect(rig.client.requests, hasLength(2));
  });

  test('a_slow_handler_does_not_count_as_a_silent_connection', () async {
    rig = await _Rig.open();
    final live = rig.client.queue(FakeReply.stream());
    final release = Completer<void>();
    rig.onResetOverride = (_) => release.future;
    rig.stream.start();
    await rig.settle();
    live.send(_reset('3'));
    await rig.settle();
    await rig.timers.advance(const Duration(minutes: 10));
    expect(live.cancelled, isFalse);
    release.complete();
    await rig.settle();
    expect(rig.stream.lastEventId, '3');
    expect(rig.stream.status, EventStreamStatus.live);
  });

  test('stop_aborts_the_request_and_ends_for_good', () async {
    rig = await _Rig.open();
    final live = rig.client.queue(FakeReply.stream());
    rig.stream.start();
    await rig.settle();
    await rig.stream.stop();
    expect(live.cancelled, isTrue);
    expect(rig.stream.status, EventStreamStatus.stopped);
    await rig.timers.advance(const Duration(minutes: 5));
    expect(rig.client.requests, hasLength(1));
  });
}
