// The server's pace (photos-share-import 4.3): a share of many small pictures meets the gateway's
// rate limit, and the import handles it as one wait of the whole import, not as a failure of each
// item. The server here is a token bucket on virtual time (burst 60, 5 requests a second, like
// the gateway's per-IP default), so a hundred pictures take minutes of waiting and no real time.

import 'dart:async';
import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:photos/import/foreground_import.dart';

import 'composition_support.dart';
import 'files_wire_support.dart' show FilesWire;
import 'library_wire_support.dart' show LibraryWire;

/// A gateway's bucket: [burst] requests at once, then [perSecond] more every second.
final class Bucket {
  Bucket(this.clock, {this.burst = 60, this.perSecond = 5})
    : _tokens = burst.toDouble(),
      _at = clock();

  final DateTime Function() clock;
  final int burst;
  final int perSecond;
  double _tokens;
  DateTime _at;

  /// How many requests were refused.
  int refused = 0;

  /// How many were taken.
  int taken = 0;

  http.Response? answer() {
    final now = clock();
    _tokens = (_tokens + now.difference(_at).inMicroseconds / 1e6 * perSecond)
        .clamp(0, burst.toDouble());
    _at = now;
    if (_tokens >= 1) {
      _tokens -= 1;
      taken++;
      return null;
    }
    refused++;
    final seconds = ((1 - _tokens) / perSecond).ceil().clamp(1, 60);
    return http.Response(
      jsonEncode({
        'type': 'urn:stube:problem:rate-limited',
        'title': 'Rate limited',
        'status': 429,
      }),
      429,
      headers: {
        'content-type': 'application/problem+json',
        'retry-after': '$seconds',
      },
    );
  }
}

void main() {
  late VirtualClock clock;
  late Composed c;
  late Bucket bucket;

  setUp(() async {
    clock = VirtualClock();
    c = await Composed.open(clock: clock);
    bucket = Bucket(clock.call);
    c.wire.reply = (r, nth) => bucket.answer();
  });
  tearDown(() => c.dispose());

  test('a_hundred_pictures_meet_the_rate_limit_and_all_arrive', () async {
    c.bridge.items = 100;
    for (var i = 0; i < 100; i++) {
      c.bridge.declared[i] = 40 + i;
    }

    await c.share();
    await c.engine.whenIdle();

    final rows = await c.rows();
    expect(rows.where((r) => r.state == 'done'), hasLength(100));
    expect(c.engine.current('b1')?.phase, ImportPhase.done);
    expect(
      c.events.whereType<ImportProgress>().where(
        (e) => e.phase == ImportPhase.paused,
      ),
      isEmpty,
      reason: 'the person has nothing to do while the server sets the pace',
    );
    expect(
      bucket.refused * 8,
      lessThan(bucket.taken),
      reason: 'the import waits as one; it does not ask once per waiting item',
    );
    expect(
      rows.map((r) => r.attempts).fold<int>(0, (a, b) => a > b ? a : b),
      0,
      reason: 'a refusal for pace is not a failed attempt of the item',
    );
    final by = <String, int>{};
    for (final r in c.wire.log) {
      final k =
          '${r.method} ${r.path.replaceAll(RegExp(r"[0-9a-f-]{36}"), ":id")}';
      by[k] = (by[k] ?? 0) + 1;
    }
    // ignore: avoid_print
    print('BY ${bucket.refused} refused, ${bucket.taken} taken: $by');
  }, timeout: const Timeout(Duration(minutes: 5)));

  http.Response refusal() => http.Response(
    jsonEncode({
      'type': 'urn:stube:problem:rate-limited',
      'title': 'Rate limited',
      'status': 429,
    }),
    429,
    headers: {'content-type': 'application/problem+json', 'retry-after': '1'},
  );

  List<ImportProgress> paused() => c.events
      .whereType<ImportProgress>()
      .where((e) => e.phase == ImportPhase.paused)
      .toList();

  group('a refusal anywhere in the run waits and goes on', () {
    for (final entry in {
      'the_library_lookup': (Req r) =>
          r.path == LibraryWire.lookupPath && r.method == 'POST',
      'the_landing_folder_read': (Req r) =>
          r.method == 'GET' && r.path.endsWith('/spaces'),
      'the_creation_of_the_file': (Req r) =>
          r.method == 'POST' && r.path == '${FilesWire.api}/files',
      'the_start_of_an_upload': (Req r) =>
          r.method == 'POST' && r.path == '/api/v1/uploads',
    }.entries) {
      test('${entry.key}_is_waited_for_once_and_the_share_arrives', () async {
        var refusedOnce = false;
        c.wire.reply = (r, nth) {
          if (refusedOnce || !entry.value(r)) return null;
          refusedOnce = true;
          return refusal();
        };

        await c.share();
        await c.engine.whenIdle();

        expect(refusedOnce, isTrue);
        expect((await c.rows()).single.state, 'done');
        expect(paused(), isEmpty);
        expect((await c.rows()).single.attempts, 0);
        expect(clock.waited, greaterThanOrEqualTo(const Duration(seconds: 2)));
      });
    }

    test(
      'a_connection_cut_right_after_a_refusal_is_not_a_lost_network',
      () async {
        var refusedOnce = false;
        c.wire.reply = (r, nth) {
          if (refusedOnce ||
              r.method != 'POST' ||
              r.path != '/api/v1/uploads') {
            return null;
          }
          refusedOnce = true;
          return refusal();
        };
        // The server turns the next chunk away before it read it, and the client sees the
        // connection go instead of the answer.
        var cuts = 0;
        c.wire.upload.loseResponse = (s) => s.method == 'PATCH' && ++cuts <= 6;

        await c.share();
        await c.engine.whenIdle();

        expect(cuts, greaterThan(0));
        final row = (await c.rows()).single;
        expect(row.state, 'done');
        expect(row.attempts, 0, reason: 'it was the refusal, not the network');
        expect(paused(), isEmpty);
      },
    );
  });

  test('a_cancel_while_the_import_waits_for_the_server_ends_it', () async {
    var refusedOnce = false;
    c.wire.reply = (r, nth) {
      if (refusedOnce || r.method != 'POST' || r.path != '/api/v1/uploads') {
        return null;
      }
      refusedOnce = true;
      return refusal();
    };
    clock.onSleep = () {
      clock.onSleep = null;
      unawaited(c.engine.cancel('b1'));
    };

    await c.share();
    await c.engine.whenIdle();

    expect(c.engine.current('b1')?.phase, ImportPhase.cancelled);
    expect(
      c.wire.log.where(
        (r) => r.method == 'POST' && r.path == '/api/v1/uploads',
      ),
      hasLength(1),
      reason: 'nothing is asked of the server once the person cancelled',
    );
  });

  test('the_end_of_the_session_stops_the_wait_for_the_server', () async {
    var refusedOnce = false;
    c.wire.reply = (r, nth) {
      if (refusedOnce || r.method != 'POST' || r.path != '/api/v1/uploads') {
        return null;
      }
      refusedOnce = true;
      return refusal();
    };
    var sleeps = 0;
    clock.onSleep = () {
      sleeps++;
      // What the session's teardown does first: the engine stops watching.
      c.engine.stopWatching();
    };

    await c.share();
    await c.engine.whenIdle();

    expect(
      sleeps,
      1,
      reason: 'the wait is left at its next look, not waited out',
    );
    expect(
      c.wire.log.where(
        (r) => r.method == 'POST' && r.path == '/api/v1/uploads',
      ),
      hasLength(1),
      reason: 'nothing is asked of the server after the session ended',
    );
  });

  test(
    'a_run_that_starts_inside_the_servers_wait_waits_it_out_first',
    () async {
      // What a run cancelled in the middle of its wait leaves behind: a deadline still open.
      c.engine.pace!.refused(const Duration(seconds: 20));
      final started = clock();
      DateTime? firstRequest;
      c.wire.reply = (r, nth) {
        firstRequest ??= clock();
        return null;
      };
      c.bridge.items = 1;
      c.bridge.declared[0] = 40;

      await c.share();
      await c.engine.whenIdle();

      expect(
        firstRequest!.difference(started),
        greaterThanOrEqualTo(const Duration(seconds: 20)),
        reason: 'nothing is asked of the server before its wait is over',
      );
      expect(c.engine.current('b1')?.phase, ImportPhase.done);
    },
  );
}
