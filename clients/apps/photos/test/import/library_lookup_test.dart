import 'dart:async';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:photos/import/library_adapters.dart';
import 'package:photos/import/remote_access.dart';

import 'library_wire_support.dart';

// A failure says one fixed word, nothing the server or the transport said.
final _fixedText = RegExp(
  r'^(RemoteAccessDenied|RemoteFailure\((unavailable|rateLimited|unauthenticated)\))$',
);

void main() {
  late LibraryWire wire;
  var current = true;
  Completer<void>? cancel;

  HttpLibraryLookup lookupOver({Duration? timeout}) => HttpLibraryLookup(
    send: wire.stube.send,
    isCurrent: () => current,
    cancel: cancel?.future,
    timeout: timeout ?? const Duration(seconds: 5),
  );

  Future<RemoteFailure> failure(Future<Object?> call) async {
    try {
      await call;
    } on RemoteFailure catch (f) {
      return f;
    }
    fail('expected a RemoteFailure');
  }

  setUp(() {
    wire = LibraryWire();
    current = true;
    cancel = null;
  });

  group('the request and the hash-keyed answer', () {
    test('asks the documented route and keys the answer by hash', () async {
      wire.library
        ..[hashN(2)] = assetN(2)
        ..[hashN(4)] = assetN(4);

      final found = await lookupOver().lookup([
        hashN(1),
        hashN(2),
        hashN(3),
        hashN(4),
      ]);

      // The wire answers in reverse order: a mapping by position would swap.
      expect(found, {hashN(2): assetN(2), hashN(4): assetN(4)});
      final request = wire.seen.single;
      expect(request.method, 'POST');
      expect(request.path, '/api/photos/v1/assets/lookup');
      expect(request.query, isEmpty);
      expect(request.body, {
        'blake3': [hashN(1), hashN(2), hashN(3), hashN(4)],
      });
      expect(request.headers['authorization'], 'Bearer ${LibraryWire.bearer}');
      expect(request.headers['content-type'], startsWith('application/json'));
      expect(request.headers.containsKey('idempotency-key'), isFalse);
    });

    test('a well-formed 200 without a hash is an authoritative miss', () async {
      expect(await lookupOver().lookup([hashN(1), hashN(2)]), isEmpty);
      wire.library[hashN(1)] = assetN(1);
      expect(await lookupOver().lookup([hashN(1), hashN(2)]), {
        hashN(1): assetN(1),
      });
    });

    test(
      'hashes in capitals are asked in lowercase and keyed as given',
      () async {
        wire.library[hashN(0xabc)] = assetN(1);
        final upper = hashN(0xabc).toUpperCase();

        final found = await lookupOver().lookup([upper, hashN(7)]);

        expect(found, {upper: assetN(1)});
        expect(wire.lookups.single, [hashN(0xabc), hashN(7)]);
      },
    );

    test(
      'repeated hashes are asked once and each caller key answered',
      () async {
        wire.library[hashN(1)] = assetN(1);

        final found = await lookupOver().lookup([hashN(1), hashN(1), hashN(2)]);

        expect(wire.lookups.single, [hashN(1), hashN(2)]);
        expect(found, {hashN(1): assetN(1)});
      },
    );

    test('nothing to ask sends nothing', () async {
      expect(await lookupOver().lookup(const []), isEmpty);
      expect(wire.seen, isEmpty);
    });

    test(
      'a hash that is not 64 hex digits is refused before any request',
      () async {
        for (final bad in [
          '',
          'abc',
          'z' * 64,
          '${hashN(1)}0',
          ' ${hashN(1)}',
        ]) {
          final f = await failure(lookupOver().lookup([hashN(2), bad]));
          expect(f.kind, RemoteFailureKind.invalidInput);
        }
        expect(wire.seen, isEmpty);
      },
    );
  });

  group('the documented limit of 1000 hashes', () {
    test('1000 distinct hashes are one request', () async {
      await lookupOver().lookup([for (var i = 0; i < 1000; i++) hashN(i)]);
      expect(wire.lookups.map((l) => l.length), [1000]);
    });

    test('more are split in order and the answers merged by hash', () async {
      for (final i in [0, 999, 1000, 1999, 2000, 2400]) {
        wire.library[hashN(i)] = assetN(i);
      }

      final found = await lookupOver().lookup([
        for (var i = 0; i < 2401; i++) hashN(i),
      ]);

      expect(wire.lookups.map((l) => l.length), [1000, 1000, 401]);
      expect(wire.lookups.expand((l) => l).toList(), [
        for (var i = 0; i < 2401; i++) hashN(i),
      ]);
      expect(found, {
        for (final i in [0, 999, 1000, 1999, 2000, 2400]) hashN(i): assetN(i),
      });
    });

    test('duplicates do not count against the limit', () async {
      final hashes = [for (var i = 0; i < 1000; i++) hashN(i)];
      await lookupOver().lookup([...hashes, ...hashes]);
      expect(wire.lookups.map((l) => l.length), [1000]);
    });

    test(
      'a later request failing gives no answer at all, not the first half',
      () async {
        wire.library[hashN(1)] = assetN(1);
        wire.answer = (path, nth, _) => nth == 1
            ? LibraryWire.problem(503, 'urn:stube:problem:unavailable')
            : null;

        final f = await failure(
          lookupOver().lookup([for (var i = 0; i < 1500; i++) hashN(i)]),
        );

        expect(f.kind, RemoteFailureKind.unavailable);
        expect(wire.lookups, hasLength(2));
      },
    );
  });

  group('only a well-formed 200 can say a hash is absent', () {
    final refusals = <String, ({int status, RemoteFailureKind kind})>{
      '400': (status: 400, kind: RemoteFailureKind.unavailable),
      '401': (status: 401, kind: RemoteFailureKind.unauthenticated),
      '404': (status: 404, kind: RemoteFailureKind.unavailable),
      '408': (status: 408, kind: RemoteFailureKind.unavailable),
      '422': (status: 422, kind: RemoteFailureKind.unavailable),
      '429': (status: 429, kind: RemoteFailureKind.rateLimited),
      '500': (status: 500, kind: RemoteFailureKind.unavailable),
      '502': (status: 502, kind: RemoteFailureKind.unavailable),
      '503': (status: 503, kind: RemoteFailureKind.unavailable),
      '302': (status: 302, kind: RemoteFailureKind.unavailable),
    };
    for (final entry in refusals.entries) {
      test('${entry.key} is an unknown, never a miss', () async {
        wire.answer = (_, _, _) => LibraryWire.problem(
          entry.value.status,
          'urn:stube:problem:whatever',
        );
        final f = await failure(lookupOver().lookup([hashN(1)]));
        expect(f.kind, entry.value.kind);
      });
    }

    test('403 is the planner\'s access-denied', () async {
      wire.answer = (_, _, _) =>
          LibraryWire.problem(403, 'urn:stube:problem:forbidden');
      await expectLater(
        lookupOver().lookup([hashN(1)]),
        throwsA(isA<RemoteAccessDenied>()),
      );
    });

    test('429 carries the server\'s Retry-After', () async {
      wire.answer = (_, _, _) => LibraryWire.problem(
        429,
        'urn:stube:problem:rate-limited',
        headers: {'retry-after': '7'},
      );
      final f = await failure(lookupOver().lookup([hashN(1)]));
      expect(f.kind, RemoteFailureKind.rateLimited);
      expect(f.retryAfter, const Duration(seconds: 7));
    });

    final malformed = <String, http.Response>{
      'not json': http.Response('<html>', 200),
      'a list': LibraryWire.json(200, <Object>[]),
      'no found': LibraryWire.json(200, {}),
      'found null': LibraryWire.json(200, {'found': null}),
      'found a list': LibraryWire.json(200, {'found': <Object>[]}),
      'a non-string id': LibraryWire.json(200, {
        'found': {hashN(1): 5},
      }),
      'a hash nobody asked': LibraryWire.json(200, {
        'found': {hashN(9): assetN(9)},
      }),
      'a capital key': LibraryWire.json(200, {
        'found': {hashN(0xab).toUpperCase(): assetN(1)},
      }),
      'an id of another type': LibraryWire.json(200, {
        'found': {
          hashN(0xab): 'stube:files:node:00000000-0000-4000-8000-000000000001',
        },
      }),
      'a bare uuid': LibraryWire.json(200, {
        'found': {hashN(0xab): '00000000-0000-4000-8000-000000000001'},
      }),
      'an empty id': LibraryWire.json(200, {
        'found': {hashN(0xab): ''},
      }),
    };
    for (final entry in malformed.entries) {
      test('${entry.key} is an unknown, never a miss', () async {
        wire.answer = (_, _, _) => entry.value;
        final f = await failure(lookupOver().lookup([hashN(0xab)]));
        expect(f.kind, RemoteFailureKind.unavailable);
      });
    }

    test('a dropped connection is an unknown', () async {
      wire.onRequest = (_, _, _) =>
          throw http.ClientException('socket: 10.0.0.9');
      final f = await failure(lookupOver().lookup([hashN(1)]));
      expect(f.kind, RemoteFailureKind.unavailable);
    });

    test(
      'a request that never answers ends as an unknown at the timeout',
      () async {
        wire.onRequest = (_, _, _) => Completer<void>().future;
        final f = await failure(
          lookupOver(timeout: const Duration(milliseconds: 40))
              .lookup([hashN(1)]),
        );
        expect(f.kind, RemoteFailureKind.unavailable);
      },
    );

    test('no failure names the host, the token, the path or a body', () async {
      final leaks = [
        for (final status in [401, 403, 404, 429, 500, 503])
          () async {
            wire.answer = (_, _, _) =>
                LibraryWire.problem(status, 'urn:stube:problem:secret-type');
            try {
              await lookupOver().lookup([hashN(1)]);
            } on Object catch (e) {
              return '$e';
            }
            return '';
          }(),
      ];
      wire.onRequest = (_, _, _) => throw const SocketException(
        'https://home.example/api?token=tok-secret',
      );
      leaks.add(() async {
        try {
          await lookupOver().lookup([hashN(1)]);
        } on Object catch (e) {
          return '$e';
        }
        return '';
      }());
      for (final text in await Future.wait(leaks)) {
        expect(text, matches(_fixedText));
        expect(text, isNot(contains('home.example')));
        expect(text, isNot(contains(LibraryWire.bearer)));
        expect(text, isNot(contains('/api')));
        expect(text, isNot(contains('secret')));
        expect(text, isNot(contains(hashN(1))));
        expect(text, isNot(contains('10.0.0.9')));
      }
    });
  });

  group('the session the answer is for', () {
    test('a session that ended before the call sends nothing', () async {
      current = false;
      final f = await failure(lookupOver().lookup([hashN(1)]));
      expect(f.kind, RemoteFailureKind.stale);
      expect(wire.seen, isEmpty);
    });

    test(
      'a session that ends while a request is in flight discards its answer',
      () async {
        wire.library[hashN(1)] = assetN(1);
        wire.onRequest = (_, _, _) => current = false;

        final f = await failure(lookupOver().lookup([hashN(1)]));

        expect(f.kind, RemoteFailureKind.stale);
      },
    );

    test(
      'a session that ends between two requests sends no second one',
      () async {
        wire.library[hashN(1)] = assetN(1);
        wire.answer = (_, nth, _) {
          if (nth == 0) current = false;
          return null;
        };

        final f = await failure(
          lookupOver().lookup([for (var i = 0; i < 1500; i++) hashN(i)]),
        );

        expect(f.kind, RemoteFailureKind.stale);
        expect(wire.lookups, hasLength(1));
      },
    );

    test('a session that comes back is still not the one asked for', () async {
      // Ended and began again while the request was out: the flag was false at
      // some point, but is true again when the answer arrives.
      wire.library[hashN(1)] = assetN(1);
      var generation = 0;
      final adapter = HttpLibraryLookup(
        send: wire.stube.send,
        isCurrent: () => generation == 0,
      );
      wire.onRequest = (_, _, _) => generation++;

      final f = await failure(adapter.lookup([hashN(1)]));

      expect(f.kind, RemoteFailureKind.stale);
    });
  });

  group('cancellation', () {
    test('a cancel seen before the call sends nothing', () async {
      cancel = Completer<void>()..complete();
      final f = await failure(lookupOver().lookup([hashN(1)]));
      expect(f.kind, RemoteFailureKind.cancelled);
      expect(wire.seen, isEmpty);
    });

    test(
      'a cancel aborts the request in flight and discards its answer',
      () async {
        cancel = Completer<void>();
        wire.library[hashN(1)] = assetN(1);
        final held = Completer<void>();
        wire.onRequest = (_, _, _) => held.future;

        final call = failure(lookupOver().lookup([hashN(1)]));
        await pumpEventQueue();
        cancel!.complete();
        final f = await call;
        held.complete();

        expect(f.kind, RemoteFailureKind.cancelled);
      },
    );

    test('a cancel between two requests sends no second one', () async {
      cancel = Completer<void>();
      wire.answer = (_, nth, _) {
        if (nth == 0) cancel!.complete();
        return null;
      };

      final f = await failure(
        lookupOver().lookup([for (var i = 0; i < 1500; i++) hashN(i)]),
      );

      expect(f.kind, RemoteFailureKind.cancelled);
      expect(wire.lookups, hasLength(1));
    });
  });
}
