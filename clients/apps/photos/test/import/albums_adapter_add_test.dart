import 'dart:async';
import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:photos/import/album_adder.dart';
import 'package:photos/import/albums_adapter.dart';
import 'package:stube_core/upload.dart';

import 'albums_adapter_support.dart';
import 'landing_files_support.dart'
    show HoldingClient, drain, thrownBy, zoneErrors;

void main() {
  late AlbumWorld w;
  late SdkAlbums albums;

  setUp(() async {
    w = await AlbumWorld.open();
    albums = w.albums();
    w.adderOver(albums);
    await w.linked();
  });
  tearDown(() async => w.close());

  Future<AlbumOutcome> step() => w.adder.step('i1');

  List<AlbumRequest> posts() => [
    for (final r in w.wire.seen)
      if (r.method == 'POST') r,
  ];

  group('the add, through the real AlbumAdder', () {
    test(
      'is one exact POST under the item key, and the item is done',
      () async {
        final out = await step();

        expect(out.result, AlbumResult.added);
        final row = await w.row();
        expect(row.state, 'done');
        expect(row.albumAdded, isTrue);
        expect(w.wire.seen.map((r) => r.method), ['GET', 'POST']);
        final post = posts().single;
        expect(
          post.url.toString(),
          'https://home.example/api/photos/v1/albums/$albumUuid/assets',
        );
        expect(post.headers['idempotency-key'], '"${row.addKey}"');
        expect(post.headers['content-type'], startsWith('application/json'));
        expect(post.headers['authorization'], 'Bearer $albumToken');
        expect(utf8.decode(post.body), '{"assets":["${assetOf(1)}"]}');
        expect(post.followRedirects, isFalse);
        expect(w.wire.members, {assetOf(1)});
        expect(w.wire.currentAtDispatch, everyElement(isTrue));
      },
    );

    test('already-present is the one skip that counts as added', () async {
      w.wire.members.add(assetOf(1));
      expect((await step()).result, AlbumResult.added);
      expect((await w.row()).albumAdded, isTrue);
    });

    test('not-found and forbidden hold the item and add nothing', () async {
      w.wire.answer = (r, _) => r.method == 'POST'
          ? jsonOf({
              'added': <Object?>[],
              'skipped': [
                {'id': assetOf(1), 'reason': 'not-found'},
              ],
            })
          : null;
      final out = await step();
      expect(out.result, AlbumResult.held);
      expect(out.reason, 'asset_hidden');
      expect((await w.row()).albumAdded, isFalse);
    });

    test(
      'a replay after a lost answer sends the same key and bytes and adds once',
      () async {
        w.wire.loseNextAnswer = true;
        final first = await step();
        expect(first.result, AlbumResult.retryLater);
        expect(w.wire.members, {
          assetOf(1),
        }, reason: 'the server carried the add out');

        w.clock = first.retryAt!.add(const Duration(seconds: 1));
        final second = await step();

        expect(second.result, AlbumResult.added);
        expect(posts(), hasLength(2));
        expect(
          posts()[0].headers['idempotency-key'],
          posts()[1].headers['idempotency-key'],
        );
        expect(posts()[0].body, posts()[1].body);
        expect(w.wire.members, {assetOf(1)});
        expect((await w.row()).albumAdded, isTrue);
      },
    );

    final classified = <String, (http.Response, AlbumResult, String)>{
      'the album limit': (
        problemOf(409, 'urn:stube:problem:photos:album-limit'),
        AlbumResult.held,
        'album_full',
      ),
      'a request in flight': (
        problemOf(409, 'urn:stube:problem:conflict'),
        AlbumResult.retryLater,
        'in_flight',
      ),
      'a reused key': (
        problemOf(422, 'urn:stube:problem:idempotency-key-reused'),
        AlbumResult.held,
        'album_unconfirmed',
      ),
      'validation': (
        problemOf(400, 'urn:stube:problem:validation'),
        AlbumResult.held,
        'album_unconfirmed',
      ),
      'forbidden': (
        problemOf(403, 'urn:stube:problem:forbidden'),
        AlbumResult.held,
        'album_refused',
      ),
      'not found': (
        problemOf(404, 'urn:stube:problem:not-found'),
        AlbumResult.held,
        'album_refused',
      ),
      'rate limiting': (
        problemOf(
          429,
          'urn:stube:problem:rate-limited',
          headers: {'retry-after': '30'},
        ),
        AlbumResult.retryLater,
        'rate_limited',
      ),
      'a server error': (
        problemOf(500, 'urn:stube:problem:internal'),
        AlbumResult.retryLater,
        'server_busy',
      ),
      'an unauthenticated token': (
        problemOf(401, 'urn:stube:problem:unauthenticated'),
        AlbumResult.retryLater,
        'sign_in_required',
      ),
    };
    for (final entry in classified.entries) {
      test(
        '${entry.key} is ${entry.value.$2.name} (${entry.value.$3}) after one POST',
        () async {
          w.refresh = () => jsonOf({
            'access_token': 'fresh-token',
            'refresh_token': 'rotated',
            'expires_in': 3600,
          });
          w.wire.answer = (r, _) => r.method == 'POST' ? entry.value.$1 : null;
          final out = await step();
          expect(out.result, entry.value.$2);
          expect(out.reason, entry.value.$3);
          expect(posts(), hasLength(1), reason: 'nothing is sent twice');
          expect((await w.row()).albumAdded, isFalse);
          if (entry.key == 'rate limiting') {
            expect(out.retryAt, w.clock.add(const Duration(seconds: 30)));
          }
        },
      );
    }

    final malformed = <String, http.Response>{
      'an empty body': http.Response('', 200),
      'an empty object': jsonOf(<String, Object?>{}),
      'a body that is not JSON': http.Response(
        '<html>$albumSecret</html>',
        200,
      ),
      'a 201': jsonOf({
        'added': [assetOf(1)],
        'skipped': <Object?>[],
      }, 201),
      'a 204': http.Response('', 204),
      'an omission': jsonOf({'added': <Object?>[], 'skipped': <Object?>[]}),
      'an unexpected id': jsonOf({
        'added': [assetOf(1), assetOf(9)],
        'skipped': <Object?>[],
      }),
      'another id only': jsonOf({
        'added': [assetOf(9)],
        'skipped': <Object?>[],
      }),
      'an overlap': jsonOf({
        'added': [assetOf(1)],
        'skipped': [
          {'id': assetOf(1), 'reason': 'already-present'},
        ],
      }),
      'a duplicate': jsonOf({
        'added': [assetOf(1), assetOf(1)],
        'skipped': <Object?>[],
      }),
      'an unknown reason': jsonOf({
        'added': <Object?>[],
        'skipped': [
          {'id': assetOf(1), 'reason': 'full'},
        ],
      }),
      'a non-string id': jsonOf({
        'added': [1],
        'skipped': <Object?>[],
      }),
    };
    for (final entry in malformed.entries) {
      test('${entry.key} is never reported as added', () async {
        w.wire.answer = (r, _) => r.method == 'POST' ? entry.value : null;
        final out = await step();
        expect(out.result, AlbumResult.held);
        expect(out.reason, 'album_unconfirmed');
        expect((await w.row()).albumAdded, isFalse);
        expect(posts(), hasLength(1));
      });
    }

    test('a changed audience between the attempt and its retry is not added silently', () async {
      w.wire.answer = (r, _) => r.method == 'POST'
          ? problemOf(409, 'urn:stube:problem:conflict')
          : null;
      final first = await step();
      expect(first.result, AlbumResult.retryLater);
      expect(posts(), hasLength(1));

      // The album gained an audience while the first attempt was in flight.
      w.wire.pages = {
        null: {
          'items': [albumJson(albumGlobal, shared: true)],
          'next_cursor': null,
        },
      };
      w.wire.answer = null;
      w.clock = first.retryAt!.add(const Duration(seconds: 1));
      final second = await step();

      expect(second.result, AlbumResult.held);
      expect(second.reason, 'audience_changed');
      expect(
        posts(),
        hasLength(1),
        reason: 'the retry re-read the list and sent no second POST',
      );
      expect(w.wire.members, isEmpty);
      expect((await w.row()).albumAdded, isFalse);
    });

    test(
      'a role withdrawn between the attempt and its retry holds it',
      () async {
        w.wire.answer = (r, _) => r.method == 'POST'
            ? problemOf(409, 'urn:stube:problem:conflict')
            : null;
        final first = await step();
        w.wire.pages = {
          null: {
            'items': [albumJson(albumGlobal, role: 'reader')],
            'next_cursor': null,
          },
        };
        w.wire.answer = null;
        w.clock = first.retryAt!.add(const Duration(seconds: 1));

        final second = await step();

        expect(second.result, AlbumResult.held);
        expect(second.reason, 'album_changed');
        expect(posts(), hasLength(1));
        expect(w.wire.members, isEmpty);
      },
    );

    test(
      'the list is read before every attempt, the add never before its list',
      () async {
        w.wire.loseNextAnswer = true;
        final first = await step();
        w.clock = first.retryAt!.add(const Duration(seconds: 1));
        await step();
        expect(w.wire.seen.map((r) => r.method), [
          'GET',
          'POST',
          'GET',
          'POST',
        ]);
      },
    );

    test('an old session sends nothing, not even the list', () async {
      w.current = false;
      final out = await step();
      expect(out.result, AlbumResult.retryLater);
      expect(out.reason, 'unavailable');
      expect(w.wire.seen, isEmpty);
    });

    test('a session that changed after the list sends no POST', () async {
      w.wire.onRequest = (r, _) {
        if (r.method == 'GET') w.current = false;
      };
      final out = await step();
      expect(out.result, AlbumResult.retryLater);
      expect(posts(), isEmpty);
      expect(w.wire.currentAtDispatch, everyElement(isTrue));
    });

    test('a 401 whose refresh fails is a wait, after one POST', () async {
      w.wire.answer = (r, _) => r.method == 'POST'
          ? problemOf(401, 'urn:stube:problem:unauthenticated')
          : null;
      final out = await step();
      expect(out.result, AlbumResult.retryLater);
      expect(posts(), hasLength(1));
      expect((await w.row()).albumAdded, isFalse);
    });

    test('a later attempt checks the session again', () async {
      w.wire.answer = (r, _) => r.method == 'POST'
          ? problemOf(409, 'urn:stube:problem:conflict')
          : null;
      final first = await step();
      w.current = false;
      w.wire.answer = null;
      w.clock = first.retryAt!.add(const Duration(seconds: 1));
      await step();
      expect(w.wire.seen.where((r) => r.method == 'POST'), hasLength(1));
    });

    test('an errors text holds no path, URL, token, key or body', () async {
      w.wire.answer = (r, _) => r.method == 'POST'
          ? problemOf(500, 'urn:stube:problem:internal')
          : null;
      final response = await albums.add(albumGlobal, [
        assetOf(1),
      ], idempotencyKey: 'key-1');
      expect('$response', isNot(contains(albumToken)));
      expect(response, isA<AlbumAddRejected>());
      final failure = (response as AlbumAddRejected).failure;
      expect('$failure', isNot(contains(albumSecret)));
      expect('$failure', isNot(contains(albumUuid)));
    });
  });

  group('the add, direct', () {
    test('refuses bad input before any request, as a closed failure', () async {
      final bad = <(String, List<String>, String)>[
        (albumGlobal, [], 'k'),
        (albumGlobal, [assetOf(1), assetOf(1)], 'k'),
        (albumGlobal, [assetOf(1)], ''),
        (albumGlobal, [assetOf(1)], 'a"b'),
        (albumUuid, [assetOf(1)], 'k'),
        (albumGlobal, ['asset-1'], 'k'),
        (albumGlobal, [for (var i = 0; i < 501; i++) assetOf(i)], 'k'),
      ];
      for (final b in bad) {
        final response = await albums.add(b.$1, b.$2, idempotencyKey: b.$3);
        expect(response, isA<AlbumAddRejected>());
        final failure = (response as AlbumAddRejected).failure;
        expect(failure, isA<UploadFailed>());
        expect((failure as UploadFailed).kind, UploadFailureKind.invalidInput);
      }
      expect(w.wire.seen, isEmpty);
    });

    test(
      'says the same bytes and key for the same item and album every time',
      () async {
        for (var i = 0; i < 3; i++) {
          await albums.add(albumGlobal, [
            assetOf(1),
            assetOf(2),
          ], idempotencyKey: 'key-1');
        }
        expect({
          for (final r in w.wire.seen) base64.encode(r.body),
        }, hasLength(1));
        expect({
          for (final r in w.wire.seen) r.headers['idempotency-key'],
        }, hasLength(1));
        expect(
          w.wire.seen.where((r) => r.headers.containsKey('idempotency-key')),
          hasLength(3),
        );
      },
    );

    test('sends the assets in the order of the caller, exactly', () async {
      final ids = [assetOf(3), assetOf(1), assetOf(2)];
      await albums.add(albumGlobal, ids, idempotencyKey: 'key-1');
      expect(
        utf8.decode(w.wire.seen.single.body),
        '{"assets":["${assetOf(3)}","${assetOf(1)}","${assetOf(2)}"]}',
      );
    });

    // The caller's list is theirs to change as soon as `add` has returned its future: the
    // guard is still settling then, so what is sent and what is checked must be the list
    // as it was when the call was made, under the key it was made with.
    final changes = <String, void Function(List<String>)>{
      'an element replaced': (ids) => ids[0] = assetOf(9),
      'an element appended': (ids) => ids.add(assetOf(9)),
      'an element removed': (ids) => ids.removeLast(),
      'the list cleared': (ids) => ids.clear(),
    };
    for (final change in changes.entries) {
      test(
        'sends and checks the list as it was asked, though ${change.key} at once',
        () async {
          final ids = [assetOf(3), assetOf(1), assetOf(2)];

          final pending = albums.add(albumGlobal, ids, idempotencyKey: 'key-1');
          change.value(ids);
          final response = await pending;

          final post = w.wire.seen.single;
          expect(
            utf8.decode(post.body),
            '{"assets":["${assetOf(3)}","${assetOf(1)}","${assetOf(2)}"]}',
          );
          expect(post.headers['idempotency-key'], '"key-1"');
          expect(response, isA<AlbumAdded>());
          expect((response as AlbumAdded).added, {
            assetOf(3),
            assetOf(1),
            assetOf(2),
          });
          expect(w.wire.members, {assetOf(3), assetOf(1), assetOf(2)});
        },
      );
    }

    final holes = <String, Map<String, Object?>>{
      'an omission': {
        'added': [assetOf(1)],
        'skipped': <Object?>[],
      },
      'an id that was not asked for in place of one that was': {
        'added': [assetOf(1), assetOf(9)],
        'skipped': <Object?>[],
      },
      'an id both added and skipped': {
        'added': [assetOf(1), assetOf(2)],
        'skipped': [
          {'id': assetOf(2), 'reason': 'already-present'},
        ],
      },
      'a skipped id that was not asked for': {
        'added': [assetOf(1)],
        'skipped': [
          {'id': assetOf(9), 'reason': 'not-found'},
        ],
      },
    };
    for (final entry in holes.entries) {
      test('${entry.key} rejects the whole answer', () async {
        w.wire.answer = (_, _) => jsonOf(entry.value);
        final response = await albums.add(albumGlobal, [
          assetOf(1),
          assetOf(2),
        ], idempotencyKey: 'key-1');
        expect(response, isA<AlbumAddRejected>());
        final failure = (response as AlbumAddRejected).failure as UploadFailed;
        expect(failure.kind, UploadFailureKind.contractViolation);
      });
    }

    test(
      'a 401 is not replayed: one POST, an unauthenticated answer',
      () async {
        w.refresh = () => jsonOf({
          'access_token': 'fresh-token',
          'refresh_token': 'rotated',
          'expires_in': 3600,
        });
        w.wire.answer = (_, _) =>
            problemOf(401, 'urn:stube:problem:unauthenticated');
        final response = await albums.add(albumGlobal, [
          assetOf(1),
        ], idempotencyKey: 'key-1');
        final failure = (response as AlbumAddRejected).failure;
        expect(failure, isA<UploadServerFailure>());
        expect((failure as UploadServerFailure).status, 401);
        expect(w.wire.seen, hasLength(1));
      },
    );

    test(
      'cancelled before the send: no dispatch, a cancelled failure',
      () async {
        final done = Completer<void>()..complete();
        final response = await w.albums(cancelled: done.future).add(
          albumGlobal,
          [assetOf(1)],
          idempotencyKey: 'k',
        );
        expect(
          ((response as AlbumAddRejected).failure as UploadFailed).kind,
          UploadFailureKind.cancelled,
        );
        expect(w.wire.seen, isEmpty);
      },
    );

    test('a failed cancel sends nothing and leaks no error', () async {
      final errors = await zoneErrors(() async {
        final failed = Future<void>.error(StateError(albumSecret));
        final response = await w.albums(cancelled: failed).add(albumGlobal, [
          assetOf(1),
        ], idempotencyKey: 'k');
        expect(
          ((response as AlbumAddRejected).failure as UploadFailed).kind,
          UploadFailureKind.cancelled,
        );
      });
      expect(errors, isEmpty);
      expect(w.wire.seen, isEmpty);
    });

    test('a stale session sends nothing', () async {
      w.current = false;
      final response = await albums.add(albumGlobal, [
        assetOf(1),
      ], idempotencyKey: 'k');
      expect(
        ((response as AlbumAddRejected).failure as UploadFailed).kind,
        UploadFailureKind.sessionUnavailable,
      );
      expect(w.wire.seen, isEmpty);
    });

    test(
      'a timeout is a network failure, and a late answer or error is ignored',
      () async {
        final held = HoldingClient();
        final errors = await zoneErrors(() async {
          final response = await w
              .albums(timeout: const Duration(milliseconds: 30), over: held)
              .add(albumGlobal, [assetOf(1)], idempotencyKey: 'k');
          expect(
            ((response as AlbumAddRejected).failure as UploadFailed).kind,
            UploadFailureKind.network,
          );
          await held.triggers.single;
          held.held.single.complete(
            http.StreamedResponse(const Stream.empty(), 200),
          );
          await drain();
        });
        expect(errors, isEmpty);
        expect(held.dispatched, 1);

        final held2 = HoldingClient();
        final errors2 = await zoneErrors(() async {
          await w
              .albums(timeout: const Duration(milliseconds: 30), over: held2)
              .add(albumGlobal, [assetOf(1)], idempotencyKey: 'k');
          held2.held.single.completeError(
            http.ClientException('late $albumSecret'),
          );
          await drain();
        });
        expect(errors2, isEmpty);
      },
    );

    test('the end of the run aborts the POST in flight', () async {
      final held = HoldingClient();
      final errors = await zoneErrors(() async {
        w.cancel = Completer<void>();
        final pending = w.albums(over: held).add(albumGlobal, [
          assetOf(1),
        ], idempotencyKey: 'k');
        await drain();
        w.cancel!.complete();
        final response = await pending;
        await held.triggers.single;
        held.held.single.complete(
          http.StreamedResponse(const Stream.empty(), 200),
        );
        await drain();
        expect(
          ((response as AlbumAddRejected).failure as UploadFailed).kind,
          UploadFailureKind.cancelled,
        );
      });
      expect(errors, isEmpty);
      expect(held.dispatched, 1);
    });

    test('a blank token sends nothing', () async {
      final other = await AlbumWorld.open(token: ' \t ');
      addTearDown(other.close);
      final response = await other.albums().add(albumGlobal, [
        assetOf(1),
      ], idempotencyKey: 'k');
      expect(response, isA<AlbumAddRejected>());
      expect(await thrownBy(other.albums().list()), isNotNull);
      expect(other.wire.seen, isEmpty);
    });
  });
}
