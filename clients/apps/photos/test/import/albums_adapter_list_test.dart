import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:photos/import/album_guard.dart';
import 'package:photos/import/remote_access.dart';

import 'albums_adapter_support.dart';
import 'landing_files_support.dart'
    show HoldingClient, drain, thrownBy, zoneErrors;

String cursorOf(int n) => 'cursor-$n+/=';

void main() {
  late AlbumWorld w;

  setUp(() async => w = await AlbumWorld.open());
  tearDown(() async => w.close());

  group('the album list', () {
    test('asks for own and shared albums and reads names, roles and the shared signal', () async {
      w.wire.pages = {
        null: {
          'items': [
            albumJson(albumGlobal, title: 'Holiday', role: 'owner'),
            albumJson(
              otherAlbumGlobal,
              title: 'Shared',
              role: 'editor',
              shared: true,
            ),
          ],
          'next_cursor': null,
        },
      };

      final listed = await w.albums().list();

      expect(w.wire.seen, hasLength(1));
      final request = w.wire.seen.single;
      expect(request.method, 'GET');
      expect(request.url.path, '/api/photos/v1/albums');
      expect(request.url.queryParameters, {'filter': 'all', 'limit': '200'});
      expect(request.headers['authorization'], 'Bearer $albumToken');
      expect(request.headers.containsKey('idempotency-key'), isFalse);
      expect(request.followRedirects, isFalse);
      expect(listed.map((a) => a.id), [albumGlobal, otherAlbumGlobal]);
      expect(listed.map((a) => a.name), ['Holiday', 'Shared']);
      expect(listed.map((a) => a.role), ['owner', 'editor']);
      expect(listed.map((a) => a.shared), [false, true]);
      expect(listed.map((a) => a.writable), [true, true]);
      expect(w.wire.currentAtDispatch, [true]);
    });

    test('a shared album the person may add to is writable', () async {
      w.wire.pages = {
        null: {
          'items': [
            albumJson(albumGlobal, role: 'contributor', shared: true),
            albumJson(otherAlbumGlobal, role: 'viewer', shared: true),
          ],
          'next_cursor': null,
        },
      };
      final listed = await w.albums().list();
      expect(listed.map((a) => a.writable), [true, false]);
    });

    for (final role in [
      'reader',
      'writer',
      'viewer',
      'Owner',
      'OWNER',
      '',
      'admin',
    ]) {
      test('the role "$role" is listed but not writable', () async {
        w.wire.pages = {
          null: {
            'items': [albumJson(albumGlobal, role: role)],
            'next_cursor': null,
          },
        };
        final listed = await w.albums().list();
        expect(listed.single.role, role);
        expect(listed.single.writable, isFalse);
      });
    }

    test('follows every page to the end, with the cursor opaque and the limit kept', () async {
      final ids = [
        for (var i = 1; i <= 5; i++)
          'stube:photos:album:01a26f42-61de-7532-a567-24ef9be7000$i',
      ];
      w.wire.pages = {
        null: {
          'items': [albumJson(ids[0]), albumJson(ids[1])],
          'next_cursor': cursorOf(1),
        },
        cursorOf(1): {
          'items': [albumJson(ids[2])],
          'next_cursor': cursorOf(2),
        },
        cursorOf(2): {
          'items': [albumJson(ids[3]), albumJson(ids[4])],
          'next_cursor': null,
        },
      };

      final listed = await w.albums().list();

      expect(listed.map((a) => a.id), ids);
      expect(w.wire.seen.map((r) => r.url.queryParameters['cursor']), [
        null,
        cursorOf(1),
        cursorOf(2),
      ]);
      expect(w.wire.seen.map((r) => r.url.queryParameters['limit']), [
        '200',
        '200',
        '200',
      ]);
      expect(w.wire.seen.map((r) => r.url.queryParameters['filter']), [
        'all',
        'all',
        'all',
      ]);
    });

    final incomplete = <String, Map<String?, Object?> Function()>{
      'a page without its next_cursor key': () => {
        null: {
          'items': [albumJson(albumGlobal)],
        },
      },
      'a second page without its next_cursor key': () => {
        null: {
          'items': [albumJson(albumGlobal)],
          'next_cursor': cursorOf(1),
        },
        cursorOf(1): {'items': <Object?>[]},
      },
      'a next_cursor that is not a string': () => {
        null: {
          'items': [albumJson(albumGlobal)],
          'next_cursor': 7,
        },
      },
      'an empty next_cursor': () => {
        null: {
          'items': [albumJson(albumGlobal)],
          'next_cursor': '',
        },
      },
      'items that are not a list': () => {
        null: {'items': 'x', 'next_cursor': null},
      },
      'a cursor that leads back to itself': () => {
        null: {
          'items': [albumJson(albumGlobal)],
          'next_cursor': cursorOf(1),
        },
        cursorOf(1): {'items': <Object?>[], 'next_cursor': cursorOf(1)},
      },
      'a cursor that repeats an earlier one': () => {
        null: {
          'items': [albumJson(albumGlobal)],
          'next_cursor': cursorOf(1),
        },
        cursorOf(1): {'items': <Object?>[], 'next_cursor': cursorOf(2)},
        cursorOf(2): {'items': <Object?>[], 'next_cursor': cursorOf(1)},
      },
      'a duplicate album id across pages': () => {
        null: {
          'items': [albumJson(albumGlobal)],
          'next_cursor': cursorOf(1),
        },
        cursorOf(1): {
          'items': [albumJson(albumGlobal, title: 'Again')],
          'next_cursor': null,
        },
      },
      'a page that is not an object': () => {null: <Object?>[]},
      'an item that is not an object': () => {
        null: {
          'items': ['x'],
          'next_cursor': null,
        },
      },
      'an item without id': () => {
        null: {
          'items': [albumJson(albumGlobal)..remove('id')],
          'next_cursor': null,
        },
      },
      'an item without title': () => {
        null: {
          'items': [albumJson(albumGlobal)..remove('title')],
          'next_cursor': null,
        },
      },
      'an item without role': () => {
        null: {
          'items': [albumJson(albumGlobal)..remove('role')],
          'next_cursor': null,
        },
      },
      'an item without shared': () => {
        null: {
          'items': [albumJson(albumGlobal)..remove('shared')],
          'next_cursor': null,
        },
      },
      'shared that is null': () => {
        null: {
          'items': [albumJson(albumGlobal, shared: null)],
          'next_cursor': null,
        },
      },
      'shared that is a string': () => {
        null: {
          'items': [albumJson(albumGlobal, shared: 'false')],
          'next_cursor': null,
        },
      },
      'an album id that is not global': () => {
        null: {
          'items': [albumJson(albumUuid)],
          'next_cursor': null,
        },
      },
      'a malformed entry on a later page': () => {
        null: {
          'items': [albumJson(albumGlobal)],
          'next_cursor': cursorOf(1),
        },
        cursorOf(1): {
          'items': [albumJson(otherAlbumGlobal)..['role'] = null],
          'next_cursor': null,
        },
      },
    };
    for (final entry in incomplete.entries) {
      test('${entry.key} is an incomplete list, never a partial one', () async {
        w.wire.pages = entry.value();
        final error = await thrownBy(w.albums().list());
        expect(error, isA<RemoteFailure>());
        expect((error! as RemoteFailure).kind, RemoteFailureKind.unavailable);
        expect(
          w.wire.seen.length,
          lessThanOrEqualTo(4),
          reason: 'the loop is bounded',
        );
        expect('$error', isNot(contains('album')));
      });
    }

    test('a list that never ends stops at a page bound and is incomplete', () async {
      w.wire.answer = (request, nth) {
        final n = nth;
        return jsonOf({
          'items': [
            albumJson(
              'stube:photos:album:01a26f42-61de-7532-a567-${n.toString().padLeft(12, '0')}',
            ),
          ],
          'next_cursor': 'page-$n',
        });
      };
      final error = await thrownBy(w.albums().list());
      expect(error, isA<RemoteFailure>());
      expect(w.wire.seen.length, greaterThan(10));
      expect(w.wire.seen.length, lessThanOrEqualTo(100));
    });

    test(
      'a cursor that needs encoding is sent encoded and arrives unchanged',
      () async {
        const cursor = 'Ab+Cd/Ef=Gh&e%f g?h#i\u00e9';
        w.wire.pages = {
          null: {
            'items': [albumJson(albumGlobal)],
            'next_cursor': cursor,
          },
          cursor: {
            'items': [albumJson(otherAlbumGlobal)],
            'next_cursor': null,
          },
        };
        final listed = await w.albums().list();
        expect(listed, hasLength(2));
        expect(w.wire.seen.last.url.queryParameters['cursor'], cursor);
        expect(w.wire.seen.last.url.query, isNot(contains('&e')));
      },
    );

    test('403 is denied', () async {
      w.wire.answer = (_, _) => problemOf(403, 'urn:stube:problem:forbidden');
      expect(await thrownBy(w.albums().list()), isA<RemoteAccessDenied>());
      expect(w.wire.seen, hasLength(1));
    });

    test('429 carries the wait and is not waited', () async {
      w.wire.answer = (_, _) => problemOf(
        429,
        'urn:stube:problem:rate-limited',
        headers: {'retry-after': '3600'},
      );
      final error = await thrownBy(w.albums().list());
      expect((error! as RemoteFailure).kind, RemoteFailureKind.rateLimited);
      expect((error as RemoteFailure).retryAfter, const Duration(hours: 1));
      expect(w.wire.seen, hasLength(1));
    });

    for (final status in [400, 404, 500, 503]) {
      test('$status is unavailable after one request', () async {
        w.wire.answer = (_, _) =>
            problemOf(status, 'urn:stube:problem:internal');
        final error = await thrownBy(w.albums().list());
        expect((error! as RemoteFailure).kind, RemoteFailureKind.unavailable);
        expect(w.wire.seen, hasLength(1));
        expect('$error', isNot(contains(albumSecret)));
      });
    }

    test(
      '401 with a refresh that works repeats the GET once with the new token',
      () async {
        w.refresh = () => jsonOf({
          'access_token': 'fresh-token',
          'refresh_token': 'rotated',
          'expires_in': 3600,
        });
        w.wire.answer = (r, nth) => nth == 0
            ? problemOf(401, 'urn:stube:problem:unauthenticated')
            : jsonOf({
                'items': [albumJson(albumGlobal)],
                'next_cursor': null,
              });

        final listed = await w.albums().list();

        expect(listed, hasLength(1));
        expect(w.wire.seen.map((r) => r.method), ['GET', 'GET']);
        expect(w.wire.seen.last.headers['authorization'], 'Bearer fresh-token');
        expect(w.wire.currentAtDispatch, [true, true]);
      },
    );

    test('401 is unauthenticated when the refresh does not work', () async {
      w.wire.answer = (_, _) =>
          problemOf(401, 'urn:stube:problem:unauthenticated');
      final error = await thrownBy(w.albums().list());
      expect(error, isA<RemoteFailure>());
      expect(w.wire.seen, hasLength(1));
    });

    test('the replay after a refresh is guarded: a session that changed meanwhile sends nothing more', () async {
      w.refresh = () => jsonOf({
        'access_token': 'fresh-token',
        'refresh_token': 'rotated',
        'expires_in': 3600,
      });
      w.wire.answer = (_, _) =>
          problemOf(401, 'urn:stube:problem:unauthenticated');
      w.wire.onRequest = (_, nth) => w.current = false;

      final error = await thrownBy(w.albums().list());

      expect(error, isA<RemoteFailure>());
      expect((error! as RemoteFailure).kind, RemoteFailureKind.stale);
      expect(
        w.wire.seen,
        hasLength(1),
        reason: 'no second GET once the session is not current',
      );
      expect(w.wire.currentAtDispatch, [true]);
    });

    test('guards: an old session, a cancelled run and a failed cancel send nothing', () async {
      w.current = false;
      expect(
        ((await thrownBy(w.albums().list()))! as RemoteFailure).kind,
        RemoteFailureKind.stale,
      );
      w.current = true;
      final done = Completer<void>()..complete();
      expect(
        ((await thrownBy(w.albums(cancelled: done.future).list()))!
                as RemoteFailure)
            .kind,
        RemoteFailureKind.cancelled,
      );
      final errors = await zoneErrors(() async {
        final failed = Future<void>.error(StateError(albumSecret));
        final error = await thrownBy(w.albums(cancelled: failed).list());
        expect((error! as RemoteFailure).kind, RemoteFailureKind.cancelled);
      });
      expect(errors, isEmpty);
      expect(w.wire.seen, isEmpty);
    });

    test(
      'a timeout is unavailable and a late reply or error is ignored',
      () async {
        final held = HoldingClient();
        final errors = await zoneErrors(() async {
          final error = await thrownBy(
            w
                .albums(timeout: const Duration(milliseconds: 30), over: held)
                .list(),
          );
          expect((error! as RemoteFailure).kind, RemoteFailureKind.unavailable);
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
          await thrownBy(
            w
                .albums(timeout: const Duration(milliseconds: 30), over: held2)
                .list(),
          );
          held2.held.single.completeError(
            http.ClientException('late $albumSecret'),
          );
          await drain();
        });
        expect(errors2, isEmpty);
        expect(held2.dispatched, 1);
      },
    );

    test('the end of the run aborts the request in flight', () async {
      final held = HoldingClient();
      final errors = await zoneErrors(() async {
        w.cancel = Completer<void>();
        final pending = thrownBy(w.albums(over: held).list());
        await drain();
        w.cancel!.complete();
        final error = await pending;
        await held.triggers.single;
        held.held.single.complete(
          http.StreamedResponse(const Stream.empty(), 200),
        );
        await drain();
        expect((error! as RemoteFailure).kind, RemoteFailureKind.cancelled);
      });
      expect(errors, isEmpty);
    });
  });

  group('the guard reads the list through the adapter', () {
    test(
      'an album that is not listed, shared or not writable holds the add',
      () async {
        final guard = AlbumGuard(w.albums());
        final batch = (await w.queue.batch('b1'))!;
        expect(await guard.check(batch, now: w.clock), AlbumVerdict.ok);

        w.wire.pages = {
          null: {
            'items': [albumJson(albumGlobal, shared: true)],
            'next_cursor': null,
          },
        };
        expect(
          await guard.check(batch, now: w.clock),
          AlbumVerdict.audienceChanged,
        );

        w.wire.pages = {
          null: {
            'items': [albumJson(albumGlobal, role: 'reader')],
            'next_cursor': null,
          },
        };
        expect(
          await guard.check(batch, now: w.clock),
          AlbumVerdict.notWritable,
        );

        w.wire.pages = {
          null: {
            'items': [albumJson(otherAlbumGlobal)],
            'next_cursor': null,
          },
        };
        expect(await guard.check(batch, now: w.clock), AlbumVerdict.missing);

        w.wire.pages = {
          null: {
            'items': [albumJson(albumGlobal)..remove('shared')],
            'next_cursor': null,
          },
        };
        expect(
          await guard.check(batch, now: w.clock),
          AlbumVerdict.unavailable,
        );

        w.wire.pages = {
          null: {
            'items': [albumJson(albumGlobal)],
          },
        };
        expect(
          await guard.check(batch, now: w.clock),
          AlbumVerdict.unavailable,
        );
      },
    );
  });
}
