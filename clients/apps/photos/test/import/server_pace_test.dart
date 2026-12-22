// What the import knows of the server's pace: one wait for the whole import, the server's own
// wait with a floor that grows while refusals go on, and a lost connection taken for a refusal
// only a moment after a real one.

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:photos/import/server_pace.dart';
import 'package:photos/import/step_failure.dart';
import 'package:stube_core/upload.dart';

import 'composition_support.dart' show VirtualClock;

void main() {
  late VirtualClock clock;
  late ServerPace pace;

  setUp(() {
    clock = VirtualClock();
    pace = ServerPace(now: clock.call, sleep: clock.sleep);
  });

  group('the wait', () {
    test('is_the_servers_own_wait_when_it_is_longer_than_the_floor', () {
      pace.refused(const Duration(seconds: 10));

      expect(pace.remaining, const Duration(seconds: 10));
    });

    test('is_never_less_than_a_floor_that_doubles_while_refusals_go_on', () {
      final waits = <int>[];
      for (var i = 0; i < 7; i++) {
        pace.refused(const Duration(seconds: 1));
        waits.add(pace.remaining.inSeconds);
        clock.sleep(pace.remaining);
      }

      expect(waits, [2, 4, 8, 16, 30, 30, 30]);
    });

    test('stays_at_the_cap_through_a_hundred_refusals_in_a_row', () async {
      final waits = <int>{};
      for (var i = 0; i < 100; i++) {
        pace.refused(null);
        waits.add(pace.remaining.inSeconds);
        await clock.sleep(pace.remaining);
      }

      expect(waits.last, 30);
      expect(waits.every((w) => w >= 2 && w <= 30), isTrue, reason: '$waits');
    });

    test(
      'starts_from_the_floor_again_once_the_server_takes_a_request',
      () async {
        for (var i = 0; i < 4; i++) {
          pace.refused(null);
          await clock.sleep(pace.remaining);
        }
        pace.accepted();
        pace.refused(null);

        expect(pace.remaining, const Duration(seconds: 2));
      },
    );

    test('is_cut_at_the_longest_whatever_the_server_asks', () {
      pace.refused(const Duration(hours: 3));

      expect(pace.remaining, const Duration(minutes: 2));
    });

    test('counts_every_refusal_so_a_step_can_tell_it_was_refused', () {
      final before = pace.refusals;
      pace.refused(null);

      expect(pace.refusals, before + 1);
    });

    test('is_waited_out_and_stops_when_asked_to', () async {
      pace.refused(const Duration(seconds: 5));

      expect(await pace.waitOut(() => false), isTrue);
      expect(pace.remaining, Duration.zero);

      pace.refused(const Duration(seconds: 5));
      final waited = clock.waited;
      expect(await pace.waitOut(() => clock.waited > waited), isFalse);
    });
  });

  group('the client', () {
    http.Client over(
      Future<http.StreamedResponse> Function(http.BaseRequest) send,
    ) => PacedClient(_Fake(send), pace);

    http.Request post() =>
        http.Request('POST', Uri.parse('https://home.example/x'))..body = 'x';

    http.StreamedResponse answer(int status, {Map<String, String>? headers}) =>
        http.StreamedResponse(
          const Stream<List<int>>.empty(),
          status,
          headers: headers ?? const {},
        );

    test('tells_the_pace_of_a_429_and_its_retry_after', () async {
      final client = over(
        (_) async => answer(429, headers: {'retry-after': '7'}),
      );

      final response = await client.send(post());

      expect(response.statusCode, 429);
      expect(pace.refusals, 1);
      expect(pace.remaining, const Duration(seconds: 7));
    });

    test('takes_a_connection_lost_a_moment_after_a_refusal_for_one', () async {
      var first = true;
      final client = over((_) async {
        if (first) {
          first = false;
          return answer(429, headers: {'retry-after': '1'});
        }
        throw http.ClientException('connection closed');
      });
      await client.send(post());
      await clock.sleep(const Duration(seconds: 3));

      final response = await client.send(post());

      expect(response.statusCode, 429);
      expect(pace.refusals, 2);
    });

    test('passes_a_lost_connection_on_when_no_refusal_came_before', () async {
      final client = over((_) async => throw http.ClientException('lost'));

      await expectLater(
        client.send(post()),
        throwsA(isA<http.ClientException>()),
      );
      expect(pace.refusals, 0);
    });

    test(
      'stops_taking_a_lost_connection_for_a_refusal_after_a_while',
      () async {
        var first = true;
        final client = over((_) async {
          if (first) {
            first = false;
            return answer(429);
          }
          throw http.ClientException('lost');
        });
        await client.send(post());
        // Each one taken for a refusal waits, and the waits are not a renewal of the last real one.
        for (var i = 0; i < 40; i++) {
          try {
            await client.send(post());
            await clock.sleep(const Duration(seconds: 2));
          } on http.ClientException {
            return;
          }
        }
        fail('a network that is really down was taken for a refusal for ever');
      },
    );
  });

  group('what an item waits', () {
    test('a_lost_connection_never_holds_an_item_longer_than_two_minutes', () {
      final action = actionFor(
        const UploadFailed(UploadFailureKind.network),
        attempts: 30,
        jitter: () => 1,
      );

      expect(action, isA<StepRetry>());
      expect((action as StepRetry).after, lessThanOrEqualTo(longestWait));
    });

    test('the_import_backoff_is_cut_at_the_same_wait', () {
      expect(backoff(40, jitter: () => 1), lessThanOrEqualTo(longestWait));
    });

    test('a_wait_the_server_asked_for_is_not_cut', () {
      final action = actionFor(
        UploadServerFailure(
          status: 429,
          problemType: 'urn:stube:problem:rate-limited',
          retryAfter: Duration(minutes: 10),
        ),
        attempts: 1,
        jitter: () => 1,
      );

      expect((action as StepRetry).after, const Duration(minutes: 10));
    });
  });
}

final class _Fake extends http.BaseClient {
  _Fake(this._send);

  final Future<http.StreamedResponse> Function(http.BaseRequest) _send;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) =>
      _send(request);
}
