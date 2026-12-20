import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:photos/import/landing_folder.dart';
import 'package:photos/import/remote_access.dart';

import 'files_wire_support.dart';
import 'landing_files_support.dart';

// Each request the SDK makes is guarded on its own, not once per SDK call.
void main() {
  late Landing t;
  setUp(() async => t = await Landing.open());
  tearDown(() => t.close());

  group('the account, household or ACL epoch changes during a check', () {
    // The recorded-folder path is: GET node, GET path, then shares and links of
    // the root and of the landing folder (the first two share a call of the SDK).
    // `ends` is the request number (1-based) at which the run stops being current.
    for (var ends = 1; ends <= 7; ends++) {
      test(
        'it ends while request $ends is out: that is the last request, nothing is confirmed',
        () async {
          await t.recordedFolder();
          t.wire.onRequest = (r, _) {
            if (t.wire.seen.length == ends) t.current = false;
          };

          final outcome = await t.landing().prepare('b1');

          expect(t.wire.dispatched, ends);
          expect(outcome.isReady, isFalse);
          expect(outcome.reason, isNot(anyOf('folder_shared')));
          expect(
            (await t.queue.landingFolder('h1'))!.verifiedAt,
            isNot(t.now.millisecondsSinceEpoch),
          );
        },
      );
    }

    test('it ends before the first request: nothing is sent', () async {
      await t.recordedFolder();
      t.current = false;

      final outcome = await t.landing().prepare('b1');

      expect(t.wire.dispatched, 0);
      expect(outcome.isReady, isFalse);
    });

    for (var ends = 1; ends <= 3; ends++) {
      test(
        'it ends during creating the folder, request $ends: no retry, no record',
        () async {
          t.wire.addFolder('Shared to Stube');
          t.wire.onRequest = (r, _) {
            if (t.wire.seen.length == ends + 1) t.current = false;
          };

          final outcome = await t.landing().prepare('b1');

          // `GET /spaces`, then the create and the SDK's second send of it.
          expect(t.wire.dispatched, ends + 1);
          expect(outcome.isReady, isFalse);
          expect(await t.queue.landingFolder('h1'), isNull);
        },
      );
    }

    test(
      'it ends between the share list and the link list of one SDK call',
      () async {
        final id = await t.recordedFolder();
        t.wire.links[id] = 1;
        t.wire.onRequest = (r, _) {
          if (r.path == '/api/v1/shares' && r.query['object'] == t.wire.root) {
            t.current = false;
          }
        };

        final outcome = await t.landing().prepare('b1');

        // The link list of the root is never asked, so the link on the landing
        // folder is never reached either: no confident answer in either direction.
        expect(
          t.wire.seen.where((r) => r.path == '/api/v1/share-links'),
          isEmpty,
        );
        expect(outcome.isReady, isFalse);
      },
    );

    test('an answer that arrives after the run ended is discarded', () async {
      final id = await t.recordedFolder();
      final held = Completer<void>();
      t.wire.onRequest = (r, _) async {
        if (r.path.endsWith('/path')) {
          t.current = false;
          await held.future;
        }
      };

      final call = t.landing().prepare('b1');
      await drain();
      held.complete();
      final outcome = await call;

      expect(outcome.isReady, isFalse);
      expect(id, isNotEmpty);
      expect(t.wire.seen.where((r) => r.path.startsWith('/api/v1')), isEmpty);
    });
  });

  test(
    'an answer kept from the sharing call is checked against the run again',
    () async {
      final id = await t.recordedFolder();
      final adapter = t.adapter();
      expect(await adapter.shareCount(id), 0);
      t.current = false;

      final e = await thrownBy(adapter.linkCount(id));

      expect(e, isA<RemoteFailure>());
      // Both lists were read by the first call; nothing more was sent.
      expect(t.wire.dispatched, 2);
    },
  );

  group('no request is dispatched once the run stopped being current', () {
    // The run stops being current after `turns` microtask turns, so the stop
    // lands in every await of the check: between two SDK requests, between the
    // two lists of one call, while a body is read, between a refusal and its
    // second send. Whatever the moment, no request leaves afterwards.
    Future<void> sweep({required bool recorded, required int upTo}) async {
      var ready = 0;
      var stopped = 0;
      // The requests a check that is never stopped makes.
      final control = await Landing.open();
      if (recorded) {
        await control.recordedFolder();
      } else {
        control.wire.addFolder('Shared to Stube');
      }
      await control.landing().prepare('b1');
      final all = control.wire.dispatched;
      await control.close();
      for (var turns = 0; turns < upTo; turns++) {
        final run = await Landing.open();
        if (recorded) {
          await run.recordedFolder();
        } else {
          run.wire.addFolder('Shared to Stube');
        }
        int? atStop;
        void hop(int left) {
          if (left == 0) {
            run.current = false;
            atStop = run.wire.dispatched;
            return;
          }
          scheduleMicrotask(() => hop(left - 1));
        }

        hop(turns);
        final outcome = await run.landing().prepare('b1');
        final stopAt = atStop;
        if (stopAt != null) {
          expect(
            run.wire.dispatched,
            stopAt,
            reason: 'a request left after the stop at turn $turns',
          );
        }
        if (outcome.isReady) {
          ready++;
          // Confirmed only if every answer was in before the stop.
          expect(
            stopAt ?? all,
            all,
            reason: 'confirmed with answers missing, stop at turn $turns',
          );
        } else {
          stopped++;
        }
        await run.close();
      }
      expect(ready, greaterThan(0));
      expect(stopped, greaterThan(0));
    }

    test('an existing landing folder', () => sweep(recorded: true, upTo: 260));
    test(
      'a name that is taken, then a fresh folder',
      () => sweep(recorded: false, upTo: 260),
    );
  });

  group('the folder is shared while the check runs', () {
    test('a link appears between the two lists of one SDK call', () async {
      final id = await t.recordedFolder();
      t.wire.onRequest = (r, _) {
        if (r.path == '/api/v1/shares' && r.query['object'] == id) {
          t.wire.links[id] = 1;
        }
      };

      final outcome = await t.landing().prepare('b1');

      expect(outcome.isReady, isFalse);
      expect(outcome.reason, 'folder_shared');
    });

    test('an ancestor is shared after the folder was checked', () async {
      final mid = t.wire.addFolder('Documents');
      final id = await t.recordedFolder(under: mid);
      t.wire.onRequest = (r, _) {
        // Asked about the root first; the middle is shared right then.
        if (r.path == '/api/v1/share-links' &&
            r.query['object'] == t.wire.root) {
          t.wire.shares[mid] = 1;
        }
      };

      final outcome = await t.landing().prepare('b1');

      expect(outcome.reason, 'folder_shared');
      expect(id, isNotEmpty);
    });
  });

  group('a cancel never lets a request out', () {
    test('a cancel that is already complete means zero dispatches', () async {
      await t.recordedFolder();
      t.cancel = Completer<void>()..complete();

      final outcome = await t.landing().prepare('b1');
      await drain();

      expect(t.wire.dispatched, 0);
      expect(outcome.isReady, isFalse);
    });

    test(
      'a cancel that already failed means zero dispatches and no zone error',
      () async {
        await t.recordedFolder();
        late LandingOutcome outcome;

        final errors = await zoneErrors(() async {
          t.cancelFuture = Future<void>.error(StateError('cancel broke'));
          outcome = await t.landing().prepare('b1');
        });

        expect(t.wire.dispatched, 0);
        expect(outcome.isReady, isFalse);
        expect(errors, isEmpty);
      },
    );

    test(
      'a cancel that completes while a request is out stops the walk',
      () async {
        await t.recordedFolder();
        t.cancel = Completer<void>();
        t.wire.onRequest = (r, _) {
          if (r.path.endsWith('/path')) t.cancel!.complete();
        };

        final outcome = await t.landing().prepare('b1');

        expect(outcome.isReady, isFalse);
        expect(t.wire.seen.where((r) => r.path.startsWith('/api/v1')), isEmpty);
      },
    );
  });

  group('a request that is out is aborted, and its late news ignored', () {
    late HoldingClient held;
    setUp(() => held = HoldingClient());

    http.StreamedResponse spaces() => http.StreamedResponse(
      Stream.value('{"items":[{"kind":"home","root":"${gid(1)}"}]}'.codeUnits),
      200,
      headers: {'content-type': 'application/json'},
    );

    Future<bool> completed(Future<void>? trigger) async {
      var done = false;
      unawaited(trigger?.then((_) => done = true));
      await drain();
      return done;
    }

    test(
      'the cancel completes the abort trigger while the call is held',
      () async {
        t.cancel = Completer<void>();
        late Object? thrown;
        final errors = await zoneErrors(() async {
          final call = thrownBy(t.adapter(over: held).homeRoot());
          await drain();
          expect(held.dispatched, 1);
          expect(await completed(held.triggers.single), isFalse);
          t.cancel!.complete();
          thrown = await call;
          expect(await completed(held.triggers.single), isTrue);
          held.held.single.complete(spaces());
          await drain();
        });

        expect(thrown, isA<RemoteFailure>());
        expect(errors, isEmpty);
        expect(held.dispatched, 1);
      },
    );

    test(
      'the timeout completes the abort trigger while the call is held',
      () async {
        late Object? thrown;
        final errors = await zoneErrors(() async {
          thrown = await thrownBy(
            t
                .adapter(over: held, timeout: const Duration(milliseconds: 40))
                .homeRoot(),
          );
          expect(await completed(held.triggers.single), isTrue);
          held.held.single.complete(spaces());
          await drain();
        });

        expect(thrown, isA<RemoteFailure>());
        expect(errors, isEmpty);
        expect(held.dispatched, 1);
      },
    );

    test('a late error after the abort is not an unhandled error', () async {
      t.cancel = Completer<void>();
      late Object? thrown;
      final errors = await zoneErrors(() async {
        final call = thrownBy(t.adapter(over: held).homeRoot());
        await drain();
        t.cancel!.complete();
        thrown = await call;
        held.held.single.completeError(http.ClientException('late'));
        await drain();
      });

      expect(thrown, isA<RemoteFailure>());
      expect(errors, isEmpty);
    });

    test('a request that was never answered is not retried by the SDK after the abort', () async {
      t.cancel = Completer<void>();
      final call = thrownBy(
        t
            .adapter(over: held)
            .createFolder(NewFolderRequest(parent: gid(1), name: 'x')),
      );
      await drain();
      t.cancel!.complete();
      expect(await call, isA<RemoteFailure>());
      await drain();
      expect(held.dispatched, 1);
    });
  });
}
