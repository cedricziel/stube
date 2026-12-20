import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:photos/import/library_adapters.dart';
import 'package:photos/import/remote_access.dart';
import 'package:stube_core/upload.dart';

import 'library_wire_support.dart';

// A failure says one fixed word, nothing the server or the transport said.
final _fixedText = RegExp(
  r'^(RemoteAccessDenied|RemoteFailure\((unavailable|rateLimited|unauthenticated)\))$',
);

void main() {
  late LibraryWire wire;
  var current = true;
  Completer<void>? cancel;

  UploaderBlobPresence presenceOver({UploadTimeouts? timeouts}) =>
      UploaderBlobPresence(
        // The in-memory server ignores an abort, so the uploader's grace for a
        // late answer is kept short.
        uploader: wire.uploader(
          timeouts:
              timeouts ??
              UploadTimeouts(abortGrace: const Duration(milliseconds: 50)),
        ),
        isCurrent: () => current,
        cancel: cancel?.future,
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
    test('asks the documented route and returns the held hashes', () async {
      wire.blobs
        ..add(hashN(2))
        ..add(hashN(4));

      final held = await presenceOver().present([
        hashN(1),
        hashN(2),
        hashN(3),
        hashN(4),
      ]);

      expect(held, {hashN(2), hashN(4)});
      final request = wire.seen.single;
      expect(request.method, 'POST');
      expect(request.path, '/api/v1/blobs/check');
      expect(request.body, {
        'hashes': [hashN(1), hashN(2), hashN(3), hashN(4)],
      });
      expect(request.headers['authorization'], 'Bearer ${LibraryWire.bearer}');
    });

    test('nothing held is an empty answer, nothing is invented', () async {
      expect(await presenceOver().present([hashN(1), hashN(2)]), isEmpty);
    });

    test('capitals are asked in lowercase and answered as given', () async {
      wire.blobs.add(hashN(0xabc));
      final upper = hashN(0xabc).toUpperCase();

      expect(await presenceOver().present([upper, hashN(7)]), {upper});
      expect(wire.checks.single, [hashN(0xabc), hashN(7)]);
    });

    test('repeated hashes are asked once', () async {
      wire.blobs.add(hashN(1));
      expect(await presenceOver().present([hashN(1), hashN(1), hashN(2)]), {
        hashN(1),
      });
      expect(wire.checks.single, [hashN(1), hashN(2)]);
    });

    test('nothing to ask sends nothing', () async {
      expect(await presenceOver().present(const []), isEmpty);
      expect(wire.seen, isEmpty);
    });

    test(
      'a hash that is not 64 hex digits is refused before any request',
      () async {
        for (final bad in ['', 'abc', 'z' * 64, '${hashN(1)}0']) {
          final f = await failure(presenceOver().present([hashN(2), bad]));
          expect(f.kind, RemoteFailureKind.invalidInput);
        }
        expect(wire.seen, isEmpty);
      },
    );
  });

  group('the documented limit of 1000 hashes', () {
    test('1000 distinct hashes are one request', () async {
      await presenceOver().present([for (var i = 0; i < 1000; i++) hashN(i)]);
      expect(wire.checks.map((l) => l.length), [1000]);
    });

    test('more are split in order and the answers merged by hash', () async {
      final held = [0, 999, 1000, 1999, 2000, 2400];
      wire.blobs.addAll(held.map(hashN));

      final present = await presenceOver().present([
        for (var i = 0; i < 2401; i++) hashN(i),
      ]);

      expect(wire.checks.map((l) => l.length), [1000, 1000, 401]);
      expect(present, held.map(hashN).toSet());
    });

    test(
      'a later request failing gives no answer at all, not the first half',
      () async {
        wire.blobs.add(hashN(1));
        wire.answer = (path, nth, _) => nth == 1
            ? LibraryWire.problem(503, 'urn:stube:problem:unavailable')
            : null;

        final f = await failure(
          presenceOver().present([for (var i = 0; i < 1500; i++) hashN(i)]),
        );

        expect(f.kind, RemoteFailureKind.unavailable);
        expect(wire.checks, hasLength(2));
      },
    );
  });

  group(
    'only an answer that accounts for every hash can say one is absent',
    () {
      final refusals = <String, ({int status, RemoteFailureKind kind})>{
        '400': (status: 400, kind: RemoteFailureKind.unavailable),
        '401': (status: 401, kind: RemoteFailureKind.unauthenticated),
        '404': (status: 404, kind: RemoteFailureKind.unavailable),
        '422': (status: 422, kind: RemoteFailureKind.unavailable),
        '429': (status: 429, kind: RemoteFailureKind.rateLimited),
        '500': (status: 500, kind: RemoteFailureKind.unavailable),
        '503': (status: 503, kind: RemoteFailureKind.unavailable),
      };
      for (final entry in refusals.entries) {
        test('${entry.key} is an unknown, never "absent"', () async {
          wire.answer = (_, _, _) => LibraryWire.problem(
            entry.value.status,
            'urn:stube:problem:whatever',
          );
          final f = await failure(presenceOver().present([hashN(1)]));
          expect(f.kind, entry.value.kind);
        });
      }

      test('403 is the planner\'s access-denied', () async {
        wire.answer = (_, _, _) =>
            LibraryWire.problem(403, 'urn:stube:problem:forbidden');
        await expectLater(
          presenceOver().present([hashN(1)]),
          throwsA(isA<RemoteAccessDenied>()),
        );
      });

      test('429 carries the server\'s Retry-After', () async {
        wire.answer = (_, _, _) => LibraryWire.problem(
          429,
          'urn:stube:problem:rate-limited',
          headers: {'retry-after': '9'},
        );
        final f = await failure(presenceOver().present([hashN(1)]));
        expect(f.kind, RemoteFailureKind.rateLimited);
        expect(f.retryAfter, const Duration(seconds: 9));
      });

      final malformed = <String, http.Response>{
        'not json': http.Response('<html>', 200),
        'an answer that skips the asked hash': LibraryWire.json(200, {
          'present': <Object>[],
          'absent': <Object>[],
        }),
        'an answer about a hash nobody asked': LibraryWire.json(200, {
          'present': <Object>[],
          'absent': [hashN(1), hashN(9)],
        }),
        'a hash both present and absent': LibraryWire.json(200, {
          'present': [
            {'blake3': hashN(1), 'expires_at': '2030-01-02T03:04:05Z'},
          ],
          'absent': [hashN(1)],
        }),
      };
      for (final entry in malformed.entries) {
        test('${entry.key} is an unknown', () async {
          wire.answer = (_, _, _) => entry.value;
          final f = await failure(presenceOver().present([hashN(1)]));
          expect(f.kind, RemoteFailureKind.unavailable);
        });
      }

      test('a dropped connection is an unknown', () async {
        wire.onRequest = (_, _, _) => throw http.ClientException('socket');
        final f = await failure(presenceOver().present([hashN(1)]));
        expect(f.kind, RemoteFailureKind.unavailable);
      });

      test(
        'a request that never answers ends as an unknown at the timeout',
        () async {
          wire.onRequest = (_, _, _) => Completer<void>().future;
          final f = await failure(
            presenceOver(
              timeouts: UploadTimeouts(
                request: const Duration(milliseconds: 40),
                abortGrace: const Duration(milliseconds: 40),
              ),
            ).present([hashN(1)]),
          );
          expect(f.kind, RemoteFailureKind.unavailable);
        },
      );

      test(
        'no failure names the host, the token, the path or a body',
        () async {
          wire.answer = (_, _, _) =>
              LibraryWire.problem(500, 'urn:stube:problem:secret-type');
          final f = await failure(presenceOver().present([hashN(1)]));
          final text = '$f';
          expect(text, matches(_fixedText));
          expect(text, isNot(contains('home.example')));
          expect(text, isNot(contains(LibraryWire.bearer)));
          expect(text, isNot(contains('/api')));
          expect(text, isNot(contains('secret')));
          expect(text, isNot(contains(hashN(1))));
        },
      );
    },
  );

  group('the session the answer is for', () {
    test('a session that ended before the call sends nothing', () async {
      current = false;
      final f = await failure(presenceOver().present([hashN(1)]));
      expect(f.kind, RemoteFailureKind.stale);
      expect(wire.seen, isEmpty);
    });

    test(
      'a session that ends while a request is in flight discards its answer',
      () async {
        wire.blobs.add(hashN(1));
        wire.onRequest = (_, _, _) => current = false;
        final f = await failure(presenceOver().present([hashN(1)]));
        expect(f.kind, RemoteFailureKind.stale);
      },
    );

    test(
      'a session that ends between two requests sends no second one',
      () async {
        wire.answer = (_, nth, _) {
          if (nth == 0) current = false;
          return null;
        };
        final f = await failure(
          presenceOver().present([for (var i = 0; i < 1500; i++) hashN(i)]),
        );
        expect(f.kind, RemoteFailureKind.stale);
        expect(wire.checks, hasLength(1));
      },
    );
  });

  group('cancellation', () {
    test('a cancel seen before the call sends nothing', () async {
      cancel = Completer<void>()..complete();
      final f = await failure(presenceOver().present([hashN(1)]));
      expect(f.kind, RemoteFailureKind.cancelled);
      expect(wire.seen, isEmpty);
    });

    test(
      'a cancel aborts the request in flight and discards its answer',
      () async {
        cancel = Completer<void>();
        wire.blobs.add(hashN(1));
        final held = Completer<void>();
        wire.onRequest = (_, _, _) => held.future;

        final call = failure(presenceOver().present([hashN(1)]));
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
        presenceOver().present([for (var i = 0; i < 1500; i++) hashN(i)]),
      );
      expect(f.kind, RemoteFailureKind.cancelled);
      expect(wire.checks, hasLength(1));
    });
  });
}
