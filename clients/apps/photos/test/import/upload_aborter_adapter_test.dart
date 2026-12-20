import 'dart:async';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:photos/import/import_cancellation.dart' show CancelReport;
import 'package:photos/import/remote_access.dart';

import 'landing_files_support.dart'
    show HoldingClient, drain, thrownBy, zoneErrors;
import 'upload_aborter_support.dart';

void main() {
  late AbortWorld w;
  final path = uploadPathOf(1);

  setUp(() async {
    w = await AbortWorld.open();
    await w.rig.shareBatch('b1');
    await w.openUpload('i1', 'b1', path);
  });
  tearDown(() async => w.close());

  group('the aborter of one account, under the real ImportCancellation', () {
    test(
      'abort_sends_one_delete_with_the_session_token_and_nothing_else',
      () async {
        final report = await w.cancellation(w.aborter()).cancelBatch('b1');

        expect(report.uploadsAborted, 1);
        expect(report.uploadsNotAborted, 0);
        expect(w.wire.requests, hasLength(1));
        final request = w.wire.requests.single;
        expect(request.method, 'DELETE');
        expect(request.url.toString(), 'https://home.example$path');
        expect(request.headers['authorization'], 'Bearer $abortToken');
        expect(request.headers.containsKey('idempotency-key'), isFalse);
        expect(request.contentLength ?? 0, 0);
        expect(
          request.followRedirects,
          isFalse,
          reason: 'a redirect is never followed',
        );
        expect(w.wire.currentAtDispatch, [true]);
      },
    );

    test('204_is_aborted', () async {
      final report = await w.cancellation(w.aborter()).cancelBatch('b1');
      expect(report.uploadsAborted, 1);
    });

    test('exact_404_not_found_is_aborted_nothing_open_is_left', () async {
      w.wire.always(problemOf(404, notFound));
      final report = await w.cancellation(w.aborter()).cancelBatch('b1');
      expect(report.uploadsAborted, 1);
      expect(w.wire.requests, hasLength(1));
    });

    final refusals = <String, http.Response Function()>{
      '404 of another type': () =>
          problemOf(404, 'urn:stube:problem:files:not-found'),
      '404 without a problem': () => http.Response('gone', 404),
      '404 with a malformed body': () => http.Response(
        '{',
        404,
        headers: {'content-type': 'application/problem+json'},
      ),
      '401': () => problemOf(401, 'urn:stube:problem:unauthenticated'),
      '403': () => problemOf(403, 'urn:stube:problem:forbidden'),
      '403 household-required': () =>
          problemOf(403, 'urn:stube:problem:household-required'),
      '409': () => problemOf(409, 'urn:stube:problem:conflict'),
      '429 with Retry-After': () => problemOf(
        429,
        'urn:stube:problem:rate-limited',
        headers: {'retry-after': '3600'},
      ),
      '500': () => problemOf(500, 'urn:stube:problem:internal'),
      '503': () => problemOf(503, 'urn:stube:problem:unavailable'),
      '302 to the same route': () => http.Response(
        '',
        302,
        headers: {'location': 'https://home.example$path'},
      ),
      '200': () => http.Response('{}', 200),
    };
    for (final entry in refusals.entries) {
      test('${entry.key}_is_not_aborted_after_exactly_one_request', () async {
        w.wire.always(entry.value());
        final report = await w.cancellation(w.aborter()).cancelBatch('b1');
        await drain();

        expect(report.uploadsAborted, 0);
        expect(report.uploadsNotAborted, 1);
        expect(w.wire.requests, hasLength(1), reason: 'no retry, no follow');
        expect(w.session.tokens.accessToken, abortToken, reason: 'no refresh');
      });
    }

    test('a_dropped_connection_is_not_aborted_after_one_request', () async {
      w.wire.reply = (_) async =>
          throw const SocketException('reset $abortSecret');
      final report = await w.cancellation(w.aborter()).cancelBatch('b1');
      await drain();
      expect(report.uploadsNotAborted, 1);
      expect(w.wire.requests, hasLength(1));
    });

    test('the_failure_kinds_are_the_fixed_ones_and_carry_no_text', () async {
      final aborter = w.aborter();
      Future<Object?> abortWith(
        http.Response? response, [
        Object? error,
      ]) async {
        w.wire.reply = (_) async {
          if (error != null) throw error;
          return http.StreamedResponse(
            Stream.value(response!.bodyBytes),
            response.statusCode,
            headers: response.headers,
          );
        };
        return thrownBy(aborter.abort(path));
      }

      expect(
        await abortWith(problemOf(403, 'urn:stube:problem:forbidden')),
        isA<RemoteAccessDenied>(),
      );
      final unauthenticated = await abortWith(
        problemOf(401, 'urn:stube:problem:unauthenticated'),
      );
      expect(
        (unauthenticated! as RemoteFailure).kind,
        RemoteFailureKind.unauthenticated,
      );
      final limited = await abortWith(
        problemOf(
          429,
          'urn:stube:problem:rate-limited',
          headers: {'retry-after': '7'},
        ),
      );
      expect((limited! as RemoteFailure).kind, RemoteFailureKind.rateLimited);
      expect((limited as RemoteFailure).retryAfter, const Duration(seconds: 7));
      final failures = [
        unauthenticated,
        limited,
        await abortWith(problemOf(500, 'urn:stube:problem:internal')),
        await abortWith(null, SocketException('reset $abortSecret')),
        await abortWith(problemOf(404, 'urn:stube:problem:other')),
      ];
      for (final failure in failures) {
        final text = '$failure';
        for (final leak in [
          abortToken,
          abortSecret,
          'home.example',
          path,
          '01a26f42',
        ]) {
          expect(text, isNot(contains(leak)));
        }
      }
      expect(
        (failures.last! as RemoteFailure).kind,
        RemoteFailureKind.unavailable,
      );
    });

    test(
      '429_is_one_request_and_the_retry_after_is_reported_not_waited',
      () async {
        w.wire.always(
          problemOf(
            429,
            'urn:stube:problem:rate-limited',
            headers: {'retry-after': '3600'},
          ),
        );
        final aborter = w.aborter();
        final error = await thrownBy(aborter.abort(path));
        await drain();

        expect(error, isA<RemoteFailure>());
        expect((error! as RemoteFailure).kind, RemoteFailureKind.rateLimited);
        expect((error as RemoteFailure).retryAfter, const Duration(hours: 1));
        expect(w.wire.requests, hasLength(1));
      },
    );

    test(
      'an_explicit_second_cancellation_is_one_delete_and_a_404_is_done',
      () async {
        final aborter = w.aborter();
        var n = 0;
        w.wire.reply = (_) async => n++ == 0
            ? http.StreamedResponse(const Stream.empty(), 204)
            : http.StreamedResponse(
                Stream.value(problemOf(404, notFound).bodyBytes),
                404,
                headers: {'content-type': 'application/problem+json'},
              );

        await aborter.abort(path);
        await aborter.abort(path);

        expect(w.wire.requests, hasLength(2));
        expect(w.wire.requests.map((r) => r.method), ['DELETE', 'DELETE']);
      },
    );

    test(
      'many_uploads_in_one_sweep_one_failure_does_not_stop_the_others',
      () async {
        for (var i = 2; i <= 40; i++) {
          await w.openUpload('i$i', 'b1', uploadPathOf(i), n: i);
        }
        w.wire.reply = (request) async => w.wire.requests.length == 3
            ? http.StreamedResponse(
                Stream.value(
                  problemOf(500, 'urn:stube:problem:internal').bodyBytes,
                ),
                500,
                headers: {'content-type': 'application/problem+json'},
              )
            : http.StreamedResponse(const Stream.empty(), 204);

        final report = await w.cancellation(w.aborter()).cancelBatch('b1');
        await drain();

        expect(w.wire.requests, hasLength(40));
        expect(
          {for (final r in w.wire.requests) r.url.path},
          hasLength(40),
          reason: 'one request per upload',
        );
        expect(report.uploadsAborted, 39);
        expect(report.uploadsNotAborted, 1);
      },
    );

    test('a_sign_out_aborts_every_batch_with_one_request_each', () async {
      await w.rig.shareBatch('b2');
      await w.openUpload('j1', 'b2', uploadPathOf(2), n: 2);

      final report = await w.cancellation(w.aborter()).signOut();

      expect(report.uploadsAborted, 2);
      expect(w.wire.requests, hasLength(2));
    });
  });

  group('the scope', () {
    test('it_is_the_canonical_origin_and_account_id_of_the_session', () async {
      expect(w.aborter().scope, adaScope);
      final other = await AbortWorld.open(
        origin: Uri.parse('HTTPS://Home.Example:443/'),
        rig: w.rig,
      );
      addTearDown(other.close);
      expect(other.aborter().scope, adaScope);
    });

    test(
      'an_aborter_of_another_account_is_skipped_by_the_cancellation',
      () async {
        final bob = await AbortWorld.open(account: 'bob', rig: w.rig);
        final report = await w.cancellation(bob.aborter()).cancelBatch('b1');
        await drain();

        expect(report.uploadsAborted, 0);
        expect(report.uploadsNotAborted, 1);
        expect(bob.wire.requests, isEmpty);
        expect(w.wire.requests, isEmpty);
      },
    );

    test(
      'an_aborter_of_another_server_is_skipped_by_the_cancellation',
      () async {
        final elsewhere = await AbortWorld.open(
          origin: Uri.parse('https://other.example'),
          rig: w.rig,
        );
        final report = await w
            .cancellation(elsewhere.aborter())
            .cancelBatch('b1');
        expect(report.uploadsAborted, 0);
        expect(elsewhere.wire.requests, isEmpty);
      },
    );

    final foreign = [
      'https://evil.example${uploadPathOf(1)}',
      'https://home.example${uploadPathOf(1)}',
      '//evil.example${uploadPathOf(1)}',
      '/api/v1/uploads/not-a-uuid',
      '/api/v1/uploads/${'1' * 40}',
      '${uploadPathOf(1)}?x=1',
      '${uploadPathOf(1)}/',
      '/api/v1/uploads/../files',
      'uploads/1',
      '',
    ];
    for (final bad in foreign) {
      test('the_path_${bad.hashCode}_is_refused_before_any_request', () async {
        final error = await thrownBy(w.aborter().abort(bad));
        expect(error, isA<RemoteFailure>());
        expect((error! as RemoteFailure).kind, RemoteFailureKind.invalidInput);
        expect(w.wire.requests, isEmpty);
        expect('$error', isNot(contains('evil')));
        expect('$error', isNot(contains(bad.isEmpty ? '\u0000' : bad)));
      });
    }

    test(
      'a_stored_foreign_path_is_counted_not_aborted_with_no_request',
      () async {
        await w.rig.shareBatch('b3');
        await w.openUpload(
          'k1',
          'b3',
          'https://evil.example${uploadPathOf(9)}',
          n: 9,
        );
        final report = await w.cancellation(w.aborter()).cancelBatch('b3');
        expect(report.uploadsNotAborted, 1);
        expect(w.wire.requests, isEmpty);
      },
    );
  });

  group('a request that outlives its run', () {
    late HoldingClient held;
    setUp(() => held = HoldingClient());

    test('a_timeout_is_not_aborted_and_a_late_reply_is_ignored', () async {
      final aborter = w.aborter(
        timeout: const Duration(milliseconds: 30),
        over: held,
      );

      final errors = await zoneErrors(() async {
        final error = await thrownBy(aborter.abort(path));
        expect(error, isA<RemoteFailure>());
        expect((error! as RemoteFailure).kind, RemoteFailureKind.unavailable);
        await held.triggers.single;
        held.held.single.complete(
          http.StreamedResponse(const Stream.empty(), 204),
        );
        await drain();
      });

      expect(errors, isEmpty);
      expect(held.dispatched, 1, reason: 'nothing is sent after the timeout');
    });

    test('a_timeout_then_a_late_error_is_ignored', () async {
      final aborter = w.aborter(
        timeout: const Duration(milliseconds: 30),
        over: held,
      );

      final errors = await zoneErrors(() async {
        expect(await thrownBy(aborter.abort(path)), isA<RemoteFailure>());
        held.held.single.completeError(SocketException('late $abortSecret'));
        await drain();
      });

      expect(errors, isEmpty);
      expect(held.dispatched, 1);
    });

    test('through_the_cancellation_a_timeout_counts_as_not_aborted', () async {
      final uploads = w.aborter(
        timeout: const Duration(milliseconds: 30),
        over: held,
      );
      late CancelReport report;
      final errors = await zoneErrors(() async {
        report = await w.cancellation(uploads).cancelBatch('b1');
        held.held.single.complete(
          http.StreamedResponse(const Stream.empty(), 204),
        );
        await drain();
      });

      expect(errors, isEmpty);
      expect(report.uploadsNotAborted, 1);
      expect(report.uploadsAborted, 0);
      expect(held.dispatched, 1);
    });

    test('the_end_of_the_run_cancels_the_request_in_flight', () async {
      final aborter = w.aborter(over: held);

      final errors = await zoneErrors(() async {
        final pending = thrownBy(aborter.abort(path));
        await drain();
        expect(held.dispatched, 1);
        w.end.complete();
        final error = await pending;
        await held.triggers.single;
        held.held.single.complete(
          http.StreamedResponse(const Stream.empty(), 204),
        );
        await drain();
        expect(error, isA<RemoteFailure>());
        expect((error! as RemoteFailure).kind, RemoteFailureKind.cancelled);
      });

      expect(errors, isEmpty);
      expect(held.dispatched, 1);
    });
  });

  group('a token that is not a usable bearer credential', () {
    final unusable = <String, String>{
      'empty': '',
      'whitespace only': ' \t\r\n ',
      'padded': ' real-token ',
      'a header split': 'real-token\r\nX-Evil: 1',
    };
    for (final entry in unusable.entries) {
      test('${entry.key}_sends_nothing_and_is_unauthenticated', () async {
        final other = await AbortWorld.open(rig: w.rig, token: entry.value);
        addTearDown(other.close);

        final error = await thrownBy(other.aborter().abort(path));
        final report = await w.cancellation(other.aborter()).cancelBatch('b1');
        await drain();

        expect(error, isA<RemoteFailure>());
        expect(
          (error! as RemoteFailure).kind,
          RemoteFailureKind.unauthenticated,
        );
        expect('$error', isNot(contains('real-token')));
        expect(report.uploadsNotAborted, 1);
        expect(other.wire.requests, isEmpty);
      });
    }

    test('a_usable_token_is_sent_exactly_as_held', () async {
      const token = 'a.b-c_d~e+f/g==';
      final other = await AbortWorld.open(rig: w.rig, token: token);
      addTearDown(other.close);

      await other.aborter().abort(path);

      expect(
        other.wire.requests.single.headers['authorization'],
        'Bearer $token',
      );
    });

    test('every_request_carries_a_well_formed_bearer', () async {
      await w.cancellation(w.aborter()).cancelBatch('b1');
      for (final request in w.wire.requests) {
        expect(
          request.headers['authorization'],
          matches(RegExp(r'^Bearer [\x21-\x7e]+$')),
        );
      }
      expect(w.wire.requests, isNotEmpty);
    });
  });

  group('the guard', () {
    test('a_run_that_is_not_current_sends_nothing', () async {
      w.current = false;
      final report = await w.cancellation(w.aborter()).cancelBatch('b1');
      expect(report.uploadsNotAborted, 1);
      expect(w.wire.requests, isEmpty);
      final error = await thrownBy(w.aborter().abort(path));
      expect((error! as RemoteFailure).kind, RemoteFailureKind.stale);
    });

    for (var from = 1; from <= 10; from++) {
      test('turning_stale_at_question_${from}_never_sends_after_it', () async {
        w.staleFromAsk = from;
        final error = await thrownBy(w.aborter().abort(path));
        await drain();

        expect(w.wire.currentAtDispatch, everyElement(isTrue));
        expect(w.wire.requests.length, lessThanOrEqualTo(1));
        if (w.wire.requests.isEmpty) {
          expect((error! as RemoteFailure).kind, RemoteFailureKind.stale);
        }
        expect(w.wire.requests.length, lessThanOrEqualTo(1));
      });
    }

    test('a_session_that_changes_before_the_send_sends_nothing', () async {
      final aborter = w.aborter();
      final pending = thrownBy(aborter.abort(path));
      w.current = false;
      final error = await pending;
      expect(w.wire.requests, isEmpty);
      expect((error! as RemoteFailure).kind, RemoteFailureKind.stale);
    });

    test('an_already_completed_cancel_sends_nothing', () async {
      w.end.complete();
      final error = await thrownBy(w.aborter().abort(path));
      expect((error! as RemoteFailure).kind, RemoteFailureKind.cancelled);
      expect(w.wire.requests, isEmpty);
    });

    test('an_already_failed_cancel_sends_nothing_and_leaks_no_error', () async {
      final errors = await zoneErrors(() async {
        final failed = Future<void>.error(StateError(abortSecret));
        final error = await thrownBy(w.aborter(cancel: failed).abort(path));
        expect((error! as RemoteFailure).kind, RemoteFailureKind.cancelled);
        expect('$error', isNot(contains(abortSecret)));
      });
      expect(errors, isEmpty);
      expect(w.wire.requests, isEmpty);
    });

    test('no_credentials_means_no_request', () async {
      await w.session.tokens.signOut();
      final error = await thrownBy(w.aborter().abort(path));
      await drain();
      expect(error, isA<RemoteFailure>());
      expect(w.wire.requests, isEmpty);
    });

    test(
      'a_refused_token_is_never_refreshed_and_no_second_request_goes_out',
      () async {
        w.wire.always(problemOf(401, 'urn:stube:problem:unauthenticated'));
        final error = await thrownBy(w.aborter().abort(path));
        await drain();
        expect(
          (error! as RemoteFailure).kind,
          RemoteFailureKind.unauthenticated,
        );
        expect(w.wire.requests, hasLength(1));
        expect(w.session.tokens.accessToken, abortToken);
      },
    );
  });
}
