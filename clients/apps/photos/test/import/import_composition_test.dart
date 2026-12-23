import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:photos/import/foreground_import.dart';
import 'package:photos/import/import_composition.dart';

import 'composition_support.dart';
import 'files_wire_support.dart' show FilesWire;
import 'foreground_support.dart' show shared;
import 'library_wire_support.dart' show assetN;
import 'planner_support.dart' show blake3Of;
import 'support.dart' show grace;

http.Response unauthenticated() =>
    FilesWire.problem(401, 'urn:stube:problem:unauthenticated');

bool isPatch(Req r) => r.method == 'PATCH';

/// A refresh endpoint that hands out a new token and counts its calls.
Future<http.Response> Function(http.Request) counting(List<int> calls) =>
    (_) async {
      calls.add(calls.length);
      return http.Response(
        jsonEncode({
          'access_token': compRefreshed,
          'refresh_token': 'comp-rotated',
          'expires_in': 3600,
        }),
        200,
      );
    };

bool isNodePath(String path) =>
    path.contains('/nodes/') && !path.endsWith('/path');

bool isNode(Req r) => r.path.contains('/nodes/') && !r.path.endsWith('/path');

void main() {
  late Composed c;

  setUp(() async => c = await Composed.open());
  tearDown(() => c.dispose());

  // Holds the first chunk of the upload on the server and returns what lets
  // its answer go; the run is then in the middle of the upload.
  Future<void Function()> midUpload() async {
    final release = c.wire.upload.hold((s) => s.method == 'PATCH');
    expect(await c.share(), Submission.queued);
    await c.wire.upload.held!.future;
    return release;
  }

  ImportPhase? phase() => c.engine.current('b1')?.phase;

  group('the share goes through the real adapters', () {
    test('share_uploads_and_links_with_a_token_on_every_request', () async {
      expect(await c.share(), Submission.queued);
      await c.engine.whenIdle();

      final hash = blake3Of(shared(40));
      expect(c.wire.upload.present, {hash});
      expect(c.wire.links.holding(hash), hasLength(1));
      expect((await c.rows()).single.state, 'done');
      expect(phase(), ImportPhase.done);
      expect(c.wire.log.every((r) => r.auth), isTrue);
      expect(
        c.wire.log.map((r) => '${r.method} ${r.path}').toSet(),
        containsAll([
          'POST /api/photos/v1/assets/lookup',
          'POST /api/v1/blobs/check',
          'POST /api/files/v1/files',
        ]),
      );
      expect(c.wire.deletes, 0);
    });

    test('each_request_goes_through_its_own_transport', () async {
      await c.share();
      await c.engine.whenIdle();

      for (final r in c.wire.log) {
        final upload =
            r.path.startsWith('/api/v1/uploads') ||
            r.path.startsWith('/api/v1/blobs/');
        expect(
          r.via,
          upload ? 'upload' : 'http',
          reason: '${r.method} ${r.path}',
        );
      }
      expect(c.wire.where('PATCH').single.via, 'upload');
    });

    test(
      'the_lookup_goes_out_once_from_the_session_and_its_answer_is_used',
      () async {
        c.wire.library.library[blake3Of(shared(40))] = assetN(1);

        await c.share();
        await c.engine.whenIdle();

        final lookups = c.wire.where('POST', '/api/photos/v1/assets/lookup');
        expect(lookups, hasLength(1));
        expect(lookups.single.auth, isTrue);
        expect(c.wire.where('POST', '/api/v1/uploads'), isEmpty);
        expect((await c.rows()).single.state, 'done');
      },
    );

    test(
      'nothing_the_app_reports_carries_a_secret_a_title_or_a_path',
      () async {
        c.wire.reply = (r, n) =>
            isPatch(r) && n == 0 ? unauthenticated() : null;
        await c.share();
        await c.engine.whenIdle();
        final said = [
          for (final e in c.events.cast<ImportProgress>())
            '${e.batchId} ${e.phase} ${e.total} ${e.settled} ${e.pausedFor}',
          '${c.engine.current('b1')?.pausedFor}',
          for (final r in c.wire.log) '${r.method} ${r.path}',
        ].join('\n');

        for (final secret in [
          compToken,
          compRefreshed,
          compRefreshToken,
          'IMG_0.jpg',
          'home.example',
          Directory.systemTemp.path,
        ]) {
          expect(said, isNot(contains(secret)), reason: secret);
        }
      },
    );
  });

  group('the session moves under a run', () {
    final causes = <String, Future<void> Function(Composed c)>{
      'the household': (c) async =>
          c.stamp.value = c.stamp.copy(household: 'h2'),
      'the token generation': (c) async =>
          c.stamp.value = c.stamp.copy(tokenGeneration: 2),
      'the ACL epoch': (c) async => c.stamp.value = c.stamp.copy(aclEpoch: 2),
      'the account': (c) async => c.stamp.value = c.stamp.copy(scope: grace),
      'the end of the session': (c) async => c.endSession(),
      'the queue generation': (c) async {
        await c.rig.cancellation.signOut();
        await c.rig.queue.recoverAfterSignIn();
      },
    };

    for (final cause in causes.entries) {
      test('${cause.key}_sends_nothing_after_the_chunk_in_flight', () async {
        final release = await midUpload();
        expect(c.composition.isCurrent(), isTrue);
        await cause.value(c);
        expect(c.composition.isCurrent(), isFalse);
        final sent = c.wire.log.length;

        release();
        await c.engine.whenIdle();

        expect(c.wire.log, hasLength(sent));
        expect(c.wire.links.created, isEmpty);
        expect(phase(), isNot(ImportPhase.done));
        expect((await c.rows()).where((r) => r.state == 'done'), isEmpty);
      });
    }

    // The request that was dispatched when the session moved is the last one:
    // each adapter looks again before it sends, so the next one never leaves.
    final firstOf = {
      'landing': (Req r) => r.method == 'GET' && r.path.contains('/nodes/'),
      'library lookup': (Req r) => r.path.endsWith('/assets/lookup'),
      'blob check': (Req r) => r.path.endsWith('/blobs/check'),
      'upload': (Req r) => r.method == 'POST' && r.path == '/api/v1/uploads',
      'link': (Req r) => r.method == 'POST' && r.path.endsWith('/v1/files'),
    };
    for (final step in firstOf.entries) {
      test(
        'a_household_switch_at_the_${step.key}_stops_the_run_there',
        () async {
          var moved = false;
          c.wire.onDispatch = (r) {
            if (!moved && step.value(r)) {
              moved = true;
              c.stamp.value = c.stamp.copy(household: 'h2');
            }
          };
          await c.share();
          await c.engine.whenIdle();

          expect(moved, isTrue);
          expect(step.value(c.wire.log.last), isTrue);
          expect(phase(), isNot(ImportPhase.done));
        },
      );
    }

    // Within one step the engine looks between requests only; each adapter
    // must look for itself before every request of its own.
    test('a_move_at_each_request_keeps_the_next_one_from_leaving', () async {
      final clean = await Composed.open();
      await clean.share();
      await clean.engine.whenIdle();
      final total = clean.wire.log.length;
      await clean.dispose();

      for (var i = 1; i < total; i++) {
        await c.dispose();
        c = await Composed.open();
        c.wire.onDispatch = (r) {
          if (c.wire.log.length == i) {
            c.stamp.value = c.stamp.copy(household: 'h2');
          }
        };
        await c.share();
        await c.engine.whenIdle();

        expect(c.wire.log, hasLength(i), reason: 'moved at request $i');
        expect(phase(), isNot(ImportPhase.done));
      }
    });

    // The answer of a request that was in flight when the session moved is
    // not used: the item is left in the state it had.
    Future<String> stateAfterMoveAt(bool Function(Req r) at) async {
      var moved = false;
      c.wire.onDispatch = (r) {
        if (!moved && at(r)) {
          moved = true;
          c.stamp.value = c.stamp.copy(household: 'h2');
        }
      };
      await c.share();
      await c.engine.whenIdle();
      expect(moved, isTrue);
      return (await c.rows()).single.state;
    }

    test('a_lookup_answered_after_the_move_is_not_used', () async {
      c.wire.library.library[blake3Of(shared(40))] = assetN(1);

      expect(
        await stateAfterMoveAt((r) => r.path.endsWith('/assets/lookup')),
        'hashing',
      );
    });

    test('a_blob_check_answered_after_the_move_is_not_used', () async {
      c.wire.upload.present.add(blake3Of(shared(40)));

      expect(
        await stateAfterMoveAt((r) => r.path.endsWith('/blobs/check')),
        'hashing',
      );
    });

    Future<void> midLanding(Future<void> Function(Composed c) move) async {
      var moved = false;
      c.wire.beforeRoute = (r) async {
        if (!moved && r.path.endsWith('/spaces')) {
          moved = true;
          await move(c);
        }
      };
      await c.share();
      await c.engine.whenIdle();
      expect(moved, isTrue);
      expect(c.wire.log.map((r) => r.path), ['/api/files/v1/spaces']);
    }

    test('a_new_queue_generation_stops_the_landing_between_requests', () {
      return midLanding((c) async {
        await c.rig.cancellation.signOut();
        await c.rig.queue.recoverAfterSignIn();
      });
    });

    test('a_queue_closing_for_sign_out_stops_the_landing_between_requests', () {
      return midLanding((c) async => c.rig.queue.closeForSignOut());
    });
  });

  group('the album step', () {
    test('adds_the_linked_file_to_the_album_with_a_token', () async {
      await c.shareToAlbum();
      await c.engine.whenIdle();

      expect(c.wire.albums.members, hasLength(1));
      expect(c.wire.where('POST', '/api/photos/v1/albums'), hasLength(1));
      expect(c.wire.log.every((r) => r.auth), isTrue);
      expect(phase(), ImportPhase.done);
    });

    test('a_household_switch_at_the_add_stops_the_run_there', () async {
      c.wire.onDispatch = (r) {
        if (r.method == 'POST' && r.path.startsWith('/api/photos/v1/albums')) {
          c.stamp.value = c.stamp.copy(household: 'h2');
        }
      };
      await c.shareToAlbum();
      await c.engine.whenIdle();

      expect(c.wire.log.last.path, startsWith('/api/photos/v1/albums'));
      expect(c.wire.where('POST', '/api/photos/v1/albums'), hasLength(1));
      expect(phase(), isNot(ImportPhase.done));
    });
  });

  group('the person cancels', () {
    test('the_open_upload_is_aborted_once_and_no_chunk_follows', () async {
      final release = await midUpload();
      expect(c.engine.runStopped, isFalse);
      expect(c.composition.isCurrent(), isTrue);

      final pending = c.engine.cancel('b1');
      expect(c.engine.runStopped, isTrue);
      expect(c.composition.isCurrent(), isFalse);
      final report = await pending;
      final sent = c.wire.log.length;
      release();
      await c.engine.whenIdle();

      expect(report.uploadsAborted, 1);
      expect(c.wire.deletes, 1);
      expect(
        c.wire.where('DELETE').single.path,
        startsWith('/api/v1/uploads/'),
      );
      expect(c.wire.where('DELETE').single.auth, isTrue);
      expect(c.wire.log.last.method, 'DELETE');
      expect(c.wire.log, hasLength(sent));
      expect(c.wire.where('PATCH'), hasLength(1));
      expect(phase(), ImportPhase.cancelled);
    });

    test('a_request_not_yet_sent_never_leaves_after_the_cancel', () async {
      Future<Object?>? cancelled;
      c.wire.onDispatch = (r) {
        if (r.path.endsWith('/assets/lookup')) {
          cancelled = c.engine.cancel('b1');
        }
      };
      await c.share();
      await c.engine.whenIdle();
      await cancelled;

      final paths = c.wire.log.map((r) => r.path);
      expect(paths, isNot(contains('/api/v1/blobs/check')));
      expect(paths, isNot(contains('/api/v1/uploads')));
      expect(c.wire.deletes, 0);
      expect(phase(), ImportPhase.cancelled);
    });

    test('a_cancel_during_the_landing_stops_its_next_request', () async {
      Future<Object?>? cancelled;
      c.wire.onDispatch = (r) {
        if (r.path.endsWith('/spaces')) cancelled = c.engine.cancel('b1');
      };
      await c.share();
      await c.engine.whenIdle();
      await cancelled;

      expect(c.wire.log.map((r) => r.path), ['/api/files/v1/spaces']);
      expect(phase(), ImportPhase.cancelled);
    });

    test('a_sign_out_with_no_run_going_stops_the_next_one', () async {
      await c.engine.signOut();

      expect(c.engine.runStopped, isTrue);
    });

    test('a_sign_out_aborts_the_upload_and_then_nothing_goes', () async {
      final release = await midUpload();

      await c.engine.signOut();
      expect(c.engine.runStopped, isTrue);
      c.endSession();
      final sent = c.wire.log.length;
      release();
      await c.engine.whenIdle();

      expect(c.wire.deletes, 1);
      expect(c.wire.log, hasLength(sent));
      expect(phase(), ImportPhase.cancelled);
    });
  });

  group('a 401', () {
    test('on_a_read_refreshes_once_and_repeats_it_once', () async {
      final refreshes = <int>[];
      await c.dispose();
      c = await Composed.open(refresh: counting(refreshes));
      c.wire.files.answer = (r, n) =>
          r.method == 'GET' && isNodePath(r.path) && n == 0
          ? unauthenticated()
          : null;

      await c.share();
      await c.engine.whenIdle();

      final first = c.wire.log.indexWhere(
        (r) => r.method == 'GET' && isNode(r),
      );
      expect(c.wire.log[first + 1].path, c.wire.log[first].path);
      expect(
        c.wire.log.where((r) => r.path == c.wire.log[first].path),
        hasLength(2),
      );
      expect(refreshes, hasLength(1));
      expect(phase(), ImportPhase.done);
    });

    test('on_the_link_create_replays_the_same_key_once', () async {
      c.wire.reply = (r, n) =>
          r.method == 'POST' && r.path.endsWith('/v1/files') && n == 0
          ? unauthenticated()
          : null;

      await c.share();
      await c.engine.whenIdle();

      final creates = c.wire.where('POST', '/v1/files');
      expect(creates, hasLength(2));
      expect(creates.first.key, isNotNull);
      expect(creates.last.key, creates.first.key);
      expect(c.wire.links.created, hasLength(1));
      expect(phase(), ImportPhase.done);
    });

    test('on_a_chunk_refreshes_but_never_sends_the_chunk_again', () async {
      final refreshes = <int>[];
      await c.dispose();
      c = await Composed.open(refresh: counting(refreshes));
      c.wire.reply = (r, n) => isPatch(r) && n == 0 ? unauthenticated() : null;

      await c.share();
      await c.engine.whenIdle();

      expect(c.wire.where('PATCH'), hasLength(1));
      expect(refreshes, hasLength(1));
      expect(phase(), ImportPhase.paused);
      expect(c.engine.current('b1')!.pausedFor, 'auth_retry');
      expect(c.wire.links.created, isEmpty);
    });

    test(
      'that_cannot_be_refreshed_pauses_the_run_with_the_engines_word',
      () async {
        await c.dispose();
        c = await Composed.open(refresh: (_) async => http.Response('{}', 500));
        c.wire.reply = (r, n) =>
            r.method == 'GET' && isNode(r) ? unauthenticated() : null;

        await c.share();
        await c.engine.whenIdle();

        expect(phase(), ImportPhase.paused);
        expect(c.engine.current('b1')!.pausedFor, 'folder_unknown');
        expect(c.wire.log.where(isNode), hasLength(1));
        expect(c.wire.links.created, isEmpty);
      },
    );
  });

  group('it is built for one session only', () {
    test('a_stamp_of_another_account_is_refused_before_anything_is_built', () {
      expect(
        () => ImportComposition(
          session: c.session,
          queue: c.rig.queue,
          area: c.rig.area,
          durable: Directory('${c.rig.stagingWorld.root.path}/account-durable'),
          read: c.reader.call,
          bridge: c.bridge,
          httpClient: c.wire,
          uploadClient: c.wire,
          stamp: () => c.stamp.copy(scope: grace),
          sessionEnded: c.ended.future,
          onAuthenticationFailure: (_) async {},
        ),
        throwsArgumentError,
      );
      expect(c.wire.log, isEmpty);
    });

    // The session's own record names the account and the server; the stamp
    // and the queue naming the same ones is not enough.
    Future<ImportComposition> composeFor({
      String origin = 'https://home.example',
      String account = 'ada',
    }) async {
      final (session, dir) = await compSession(
        (_) async => http.Response('{}', 500),
        originText: origin,
        accountId: account,
      );
      addTearDown(() => dir.delete(recursive: true));
      return c.compose(session);
    }

    test('a_session_of_another_account_is_refused_with_nothing_sent', () async {
      await expectLater(composeFor(account: 'grace'), throwsArgumentError);
      expect(c.wire.log, isEmpty);
    });

    test('a_session_of_another_server_is_refused_with_nothing_sent', () async {
      await expectLater(
        composeFor(origin: 'https://other.example'),
        throwsArgumentError,
      );
      expect(c.wire.log, isEmpty);
    });

    test('another_port_is_another_server', () async {
      await expectLater(
        composeFor(origin: 'https://home.example:8443'),
        throwsArgumentError,
      );
    });

    test('other_spellings_of_the_same_origin_are_the_same_server', () async {
      for (final origin in [
        'https://home.example/',
        'https://HOME.example',
        'https://home.example:443',
        'HTTPS://Home.Example:443/',
      ]) {
        expect(await composeFor(origin: origin), isA<ImportComposition>());
      }
    });

    test('the_session_of_the_queue_builds', () async {
      expect(await composeFor(), isA<ImportComposition>());
    });

    test('the_engine_can_check_the_library', () async {
      expect((await composeFor()).engine.library, isNotNull);
    });

    test('no_screen_or_route_constructs_it_yet', () {
      final owners = <String>[];
      for (final f in Directory('lib').listSync(recursive: true)) {
        if (f is! File || !f.path.endsWith('.dart')) continue;
        if (f.path.startsWith('lib/import/')) continue;
        final text = f.readAsStringSync();
        if (RegExp(
          r'\b(ImportComposition|ForegroundImport|ShareGate|ShareIntake|'
          r'ShareDecision|ShareConfirmationSheet)\(',
        ).hasMatch(text)) {
          owners.add(f.path);
        }
      }
      expect(owners, isEmpty);
    });
  });
}
