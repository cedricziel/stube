import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:photos/import/files_links.dart';
import 'package:photos/import/import_linker.dart';

import 'files_links_support.dart';
import 'files_wire_support.dart' show gid;
import 'landing_files_support.dart'
    show HoldingClient, drain, thrownBy, zoneErrors;

// The run is asked before and after every request, the SDK's own re-sends
// included; a run that is over sends nothing and believes nothing.
void main() {
  late Links t;
  setUp(() async => t = await Links.open());
  tearDown(() => t.close());

  String shape(LinkResponse r) => switch (r) {
    LinkCreated() => 'created',
    LinkConflict() => 'conflict',
    LinkRejected(:final failure) => 'failed:${failure.kind.name}',
  };

  Future<LinkResponse> create() =>
      t.adapter().createFile(t.request(), idempotencyKey: 'k-1');

  group('a run that is over sends nothing', () {
    test(
      'not current: create, node and children say why and send nothing',
      () async {
        t.current = false;

        expect(shape(await create()), 'failed:sessionUnavailable');
        expect(
          '${await thrownBy(t.adapter().node(gid(9, kind: 'file')))}',
          'RemoteFailure(stale)',
        );
        expect(
          '${await thrownBy(t.adapter().children(t.wire.landing))}',
          'RemoteFailure(stale)',
        );
        expect(t.wire.dispatched, 0);
      },
    );

    test('a cancel that is already complete', () async {
      t.cancel = Completer<void>()..complete();

      expect(shape(await create()), 'failed:cancelled');
      expect(
        '${await thrownBy(t.adapter().node(gid(9, kind: 'file')))}',
        'RemoteFailure(cancelled)',
      );
      expect(
        '${await thrownBy(t.adapter().children(t.wire.landing))}',
        'RemoteFailure(cancelled)',
      );
      expect(t.wire.dispatched, 0);
    });

    test(
      'a cancel that already failed, with no error left in the zone',
      () async {
        late String shown;
        final errors = await zoneErrors(() async {
          t.cancelFuture = Future<void>.error(StateError('gone'));
          shown = shape(await create());
        });

        expect(shown, 'failed:cancelled');
        expect(errors, isEmpty);
        expect(t.wire.dispatched, 0);
      },
    );

    test('a cancel wins over a run that is also stale', () async {
      t.cancel = Completer<void>()..complete();
      t.current = false;

      expect(shape(await create()), 'failed:cancelled');
    });
  });

  group('the SDK re-sends under the guard', () {
    test('a dropped connection: the run ends before the re-send', () async {
      t.wire.onRequest = (r, nth) {
        if (r.method == 'POST') {
          t.current = false;
          throw http.ClientException('lost');
        }
      };

      expect(shape(await create()), 'failed:sessionUnavailable');
      expect(t.wire.creates, hasLength(1));
      expect(t.wire.created, isEmpty);
    });

    test('a 409 answer: the run ends before the re-send', () async {
      t.wire.addFile('IMG_i1.jpg', blake3: 'f' * 64);
      t.wire.onRequest = (r, nth) {
        if (r.method == 'POST') t.current = false;
      };

      expect(shape(await create()), 'failed:sessionUnavailable');
      expect(t.wire.creates, hasLength(1));
    });

    test('a cancel during the first request ends the re-send too', () async {
      t.cancel = Completer<void>();
      t.wire.onRequest = (r, nth) {
        if (r.method == 'POST') {
          t.cancel!.complete();
          throw http.ClientException('lost');
        }
      };

      expect(shape(await create()), 'failed:cancelled');
      expect(t.wire.creates, hasLength(1));
    });

    test(
      'a re-send that is allowed is the same key and the same bytes',
      () async {
        t.wire.loseCreateAnswers = 1;

        expect(shape(await create()), 'created');
        final posts = t.wire.creates;
        expect(posts, hasLength(2));
        expect(posts[1].raw, posts[0].raw);
        expect(posts[1].headers['idempotency-key'], '"k-1"');
        expect(posts[0].headers['idempotency-key'], '"k-1"');
      },
    );
  });

  group('an answer that arrives after the run ended is not believed', () {
    test('a 201 after the run stopped being current is not created', () async {
      t.wire.onRequest = (r, nth) {
        if (r.method == 'POST') t.current = false;
      };

      expect(shape(await create()), 'failed:sessionUnavailable');
      expect(t.wire.created, hasLength(1));
    });

    test(
      'through the linker the item is not done and nothing is recorded',
      () async {
        t.wire.onRequest = (r, nth) {
          if (r.method == 'POST') t.current = false;
        };

        final outcome = await t.linker().link('i1');

        expect(outcome.result, isNot(LinkResult.linked));
        expect((await t.row()).state, 'linking');
        expect((await t.row()).fileId, isNull);
      },
    );

    test('a node read and a page: the answer is dropped', () async {
      final file = t.wire.addFile('a.jpg', blake3: contentHash);
      t.wire.onRequest = (r, nth) => t.current = false;

      expect(
        '${await thrownBy(t.adapter().node(file))}',
        'RemoteFailure(stale)',
      );
      t.current = true;
      expect(
        '${await thrownBy(t.adapter().children(t.wire.landing))}',
        'RemoteFailure(stale)',
      );
    });
  });

  group('after each request of a whole run', () {
    for (final scenario in [
      'a taken name, then a rename',
      'a same-hash file in the way',
      'a listing of three pages after a 422',
    ]) {
      test(scenario, () async {
        void arrange(Links l) {
          switch (scenario) {
            case 'a taken name, then a rename':
              l.wire.addFile('IMG_i1.jpg', blake3: 'f' * 64);
            case 'a same-hash file in the way':
              l.wire.addFile('IMG_i1.jpg', blake3: contentHash);
            default:
              l.wire.pageSize = 1;
              l.wire.addFile('a.jpg', blake3: 'a' * 64);
              l.wire.addFile('b.jpg', blake3: 'b' * 64);
              l.wire.addFile('c.jpg', blake3: contentHash);
              l.wire.answer = (r, nth) => r.method == 'POST' && nth == 0
                  ? http.Response(
                      '{"type":"urn:stube:problem:idempotency-key-reused","title":"t","status":422}',
                      422,
                      headers: {'content-type': 'application/problem+json'},
                    )
                  : null;
          }
        }

        arrange(t);
        await t.linker().link('i1');
        final total = t.wire.dispatched;
        expect(total, greaterThan(2));
        await t.close();

        for (var stop = 1; stop < total; stop++) {
          t = await Links.open();
          arrange(t);
          t.wire.onRequest = (r, nth) {
            if (t.wire.dispatched == stop) t.current = false;
          };

          final outcome = await t.linker().link('i1');

          expect(t.wire.dispatched, stop, reason: 'stop after request $stop');
          expect(
            outcome.result,
            isNot(LinkResult.linked),
            reason: 'stop $stop',
          );
          expect((await t.row()).state, isNot('done'), reason: 'stop $stop');
          if (stop < total - 1) await t.close();
        }
      });
    }
  });

  group('a request that is out', () {
    late HoldingClient held;
    setUp(() => held = HoldingClient());

    Future<bool> completed(Future<void>? trigger) async {
      var done = false;
      unawaited(trigger?.then((_) => done = true));
      await drain();
      return done;
    }

    http.StreamedResponse created() => http.StreamedResponse(
      Stream.value(
        '{"id":"${gid(500, kind: 'file')}","kind":"file","name":"IMG_i1.jpg",'
                '"parent":"${t.wire.landing}","blake3":"$contentHash"}'
            .codeUnits,
      ),
      201,
      headers: {'content-type': 'application/json'},
    );

    test(
      'the cancel completes the abort trigger, and a late answer is ignored',
      () async {
        t.cancel = Completer<void>();
        late String shown;
        final errors = await zoneErrors(() async {
          final call = t
              .adapter(over: held)
              .createFile(t.request(), idempotencyKey: 'k-1');
          await drain();
          expect(held.dispatched, 1);
          expect(await completed(held.triggers.single), isFalse);
          t.cancel!.complete();
          shown = shape(await call);
          expect(await completed(held.triggers.single), isTrue);
          held.held.single.complete(created());
          await drain();
        });

        expect(shown, 'failed:cancelled');
        expect(errors, isEmpty);
        expect(held.dispatched, 1);
      },
    );

    test(
      'the timeout completes the abort trigger and a late error is ignored',
      () async {
        late String shown;
        final errors = await zoneErrors(() async {
          shown = shape(
            await t
                .adapter(over: held, timeout: const Duration(milliseconds: 40))
                .createFile(t.request(), idempotencyKey: 'k-1'),
          );
          expect(await completed(held.triggers.single), isTrue);
          held.held.single.completeError(http.ClientException('late'));
          await drain();
        });

        expect(shown, 'failed:network');
        expect(errors, isEmpty);
        expect(held.dispatched, 1);
      },
    );

    test('nothing is sent again after the abort', () async {
      final call = t
          .adapter(over: held, timeout: const Duration(milliseconds: 40))
          .createFile(t.request(), idempotencyKey: 'k-1');
      expect(shape(await call), 'failed:network');
      await drain();
      expect(held.dispatched, 1);
    });
  });
}
