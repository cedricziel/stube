import 'dart:async';
import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:photos/import/library_adapters.dart';
import 'package:photos/import/remote_access.dart';
import 'package:stube_api/stube_api.dart';
import 'package:stube_core/upload.dart';

import 'library_wire_support.dart';

// Nothing is dispatched once the run is over, and a request that was
// dispatched is aborted for real and its late news is ignored. The lookup is
// watched through a spy `AuthenticatedSend`, which counts a call the moment it
// is made; the presence check through the transport under the SDK uploader.

/// An `http.Client` that holds every request until the test answers it, and
/// notes the abort trigger the request was given.
final class HoldingClient extends http.BaseClient {
  int dispatched = 0;
  final List<Future<void>?> triggers = [];
  final List<Completer<http.StreamedResponse>> held = [];

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) {
    dispatched++;
    triggers.add(request is http.Abortable ? request.abortTrigger : null);
    final completer = Completer<http.StreamedResponse>();
    held.add(completer);
    return completer.future;
  }
}

Future<bool> completed(Future<void>? trigger) async {
  var done = false;
  unawaited(trigger?.then((_) => done = true));
  await drain();
  return done;
}

/// A `send` that counts calls synchronously and holds every answer.
final class SendSpy {
  int calls = 0;
  final List<Future<void>?> triggers = [];
  final List<Completer<http.Response>> held = [];

  /// When set, a call is answered at once with this instead of being held.
  http.Response Function(int nth)? answerWith;

  /// Runs when a call is made.
  void Function(int nth)? onCall;

  Future<http.Response> call(
    String method,
    String path, {
    Map<String, String> headers = const {},
    Stream<List<int>>? body,
    int? contentLength,
    Future<void>? abortTrigger,
  }) {
    final nth = calls++;
    triggers.add(abortTrigger);
    onCall?.call(nth);
    final answer = answerWith;
    if (answer != null) return Future.value(answer(nth));
    final completer = Completer<http.Response>();
    held.add(completer);
    return completer.future;
  }
}

Future<void> drain() async {
  for (var i = 0; i < 5; i++) {
    await Future<void>.delayed(Duration.zero);
  }
  await pumpEventQueue();
}

/// The errors that escaped into the zone while [body] and what it left
/// running played out.
Future<List<Object>> zoneErrors(Future<void> Function() body) async {
  final errors = <Object>[];
  final done = Completer<void>();
  Object? bodyError;
  StackTrace? bodyStack;
  unawaited(
    runZonedGuarded(() async {
      try {
        await body();
      } on Object catch (e, s) {
        bodyError = e;
        bodyStack = s;
      }
      await drain();
      done.complete();
    }, (e, s) => errors.add(e)),
  );
  await done.future;
  if (bodyError != null) Error.throwWithStackTrace(bodyError!, bodyStack!);
  return errors;
}

Future<RemoteFailure> failure(Future<Object?> call) async {
  try {
    await call;
  } on RemoteFailure catch (f) {
    return f;
  }
  fail('expected a RemoteFailure');
}

http.Response hitFor(List<String> asked) => LibraryWire.json(200, {
  'found': {for (final h in asked) h: assetN(1)},
});

void main() {
  var current = true;
  setUp(() => current = true);

  group('lookup: nothing is dispatched after the run is over', () {
    HttpLibraryLookup over(SendSpy spy, {Future<void>? cancel}) =>
        HttpLibraryLookup(
          send: spy.call,
          isCurrent: () => current,
          cancel: cancel,
          timeout: const Duration(seconds: 5),
        );

    test('a cancel that is already complete means zero sends', () async {
      final spy = SendSpy();
      final f = await failure(
        over(spy, cancel: Future<void>.value()).lookup([hashN(1)]),
      );
      await drain();

      expect(f.kind, RemoteFailureKind.cancelled);
      expect(spy.calls, 0);
    });

    test(
      'a cancel that already failed means zero sends and no zone error',
      () async {
        final spy = SendSpy();
        late RemoteFailure f;
        final errors = await zoneErrors(() async {
          f = await failure(
            over(
              spy,
              cancel: Future<void>.error(StateError('cancel broke')),
            ).lookup([hashN(1)]),
          );
        });

        expect(f.kind, RemoteFailureKind.cancelled);
        expect(spy.calls, 0);
        expect(errors, isEmpty);
      },
    );

    test(
      'a cancel that completes while a chunk is out sends no further chunk',
      () async {
        final spy = SendSpy();
        final cancel = Completer<void>();
        spy
          ..onCall = (nth) {
            if (nth == 0) cancel.complete();
          }
          ..answerWith = (_) => hitFor([hashN(0)]);

        final f = await failure(
          over(
            spy,
            cancel: cancel.future,
          ).lookup([for (var i = 0; i < 1500; i++) hashN(i)]),
        );
        await drain();

        expect(f.kind, RemoteFailureKind.cancelled);
        expect(spy.calls, 1);
      },
    );

    test(
      'a session that ends in the turn before the send means zero sends',
      () async {
        final spy = SendSpy();
        scheduleMicrotask(() => current = false);

        final f = await failure(over(spy).lookup([hashN(1)]));
        await drain();

        expect(f.kind, RemoteFailureKind.stale);
        expect(spy.calls, 0);
      },
    );

    test(
      'a session that ends in the turn before the second send means one send',
      () async {
        final spy = SendSpy();
        spy.answerWith = (nth) {
          scheduleMicrotask(() => current = false);
          return hitFor([hashN(0)]);
        };

        final f = await failure(
          over(spy).lookup([for (var i = 0; i < 1500; i++) hashN(i)]),
        );
        await drain();

        expect(f.kind, RemoteFailureKind.stale);
        expect(spy.calls, 1);
      },
    );
  });

  group(
    'lookup: a dispatched request is aborted, and its late news ignored',
    () {
      Future<void> completesWithin(Future<void>? trigger) async {
        expect(
          trigger,
          isNotNull,
          reason: 'the transport was given no trigger',
        );
        var done = false;
        unawaited(trigger!.then((_) => done = true));
        await drain();
        expect(done, isTrue, reason: 'the abort trigger never completed');
      }

      test('the cancel completes the trigger while the call is held', () async {
        final spy = SendSpy();
        final cancel = Completer<void>();
        final lookup = HttpLibraryLookup(
          send: spy.call,
          isCurrent: () => current,
          cancel: cancel.future,
          timeout: const Duration(seconds: 5),
        );

        late RemoteFailure f;
        final errors = await zoneErrors(() async {
          final call = failure(lookup.lookup([hashN(1)]));
          await drain();
          expect(spy.calls, 1);
          var open = true;
          unawaited(spy.triggers.single?.then((_) => open = false));
          await drain();
          expect(open, isTrue, reason: 'aborted before anything happened');
          cancel.complete();
          f = await call;
          await completesWithin(spy.triggers.single);
          // The held call now answers, then another one fails: both are news
          // about a request nobody waits for.
          spy.held.single.complete(hitFor([hashN(1)]));
          await drain();
        });

        expect(f.kind, RemoteFailureKind.cancelled);
        expect(errors, isEmpty);
        expect(spy.calls, 1);
      });

      test(
        'the timeout completes the trigger while the call is held',
        () async {
          final spy = SendSpy();
          final lookup = HttpLibraryLookup(
            send: spy.call,
            isCurrent: () => current,
            timeout: const Duration(milliseconds: 40),
          );

          late RemoteFailure f;
          final errors = await zoneErrors(() async {
            f = await failure(lookup.lookup([hashN(1)]));
            await completesWithin(spy.triggers.single);
            spy.held.single.complete(hitFor([hashN(1)]));
            await drain();
          });

          expect(f.kind, RemoteFailureKind.unavailable);
          expect(errors, isEmpty);
          expect(spy.calls, 1);
        },
      );

      test('a late error after the abort is not an unhandled error', () async {
        final spy = SendSpy();
        final cancel = Completer<void>();
        final lookup = HttpLibraryLookup(
          send: spy.call,
          isCurrent: () => current,
          cancel: cancel.future,
        );

        late RemoteFailure f;
        final errors = await zoneErrors(() async {
          final call = failure(lookup.lookup([hashN(1)]));
          await drain();
          cancel.complete();
          f = await call;
          spy.held.single.completeError(http.ClientException('late'));
          await drain();
        });

        expect(f.kind, RemoteFailureKind.cancelled);
        expect(errors, isEmpty);
      });

      test(
        'a late error after the timeout is not an unhandled error',
        () async {
          final spy = SendSpy();
          final lookup = HttpLibraryLookup(
            send: spy.call,
            isCurrent: () => current,
            timeout: const Duration(milliseconds: 40),
          );

          late RemoteFailure f;
          final errors = await zoneErrors(() async {
            f = await failure(lookup.lookup([hashN(1)]));
            spy.held.single.completeError(http.ClientException('late'));
            await drain();
          });

          expect(f.kind, RemoteFailureKind.unavailable);
          expect(errors, isEmpty);
        },
      );
    },
  );

  group('presence: nothing is dispatched after the run is over', () {
    late LibraryWire wire;
    setUp(() => wire = LibraryWire());

    UploaderBlobPresence over({
      Future<void>? cancel,
      UploadTimeouts? timeouts,
    }) => UploaderBlobPresence(
      uploader: wire.uploader(
        timeouts:
            timeouts ??
            UploadTimeouts(abortGrace: const Duration(milliseconds: 50)),
      ),
      isCurrent: () => current,
      cancel: cancel,
    );

    test('a cancel that is already complete means zero dispatches', () async {
      final f = await failure(
        over(cancel: Future<void>.value()).present([hashN(1)]),
      );
      await drain();

      expect(f.kind, RemoteFailureKind.cancelled);
      expect(wire.dispatched, 0);
    });

    test(
      'a cancel that already failed means zero dispatches and no zone error',
      () async {
        late RemoteFailure f;
        final errors = await zoneErrors(() async {
          f = await failure(
            over(cancel: Future<void>.error(StateError('cancel broke')))
                .present([hashN(1)]),
          );
        });

        expect(f.kind, RemoteFailureKind.cancelled);
        expect(wire.dispatched, 0);
        expect(errors, isEmpty);
      },
    );

    test(
      'a session that ends in the turn before the send means zero dispatches',
      () async {
        scheduleMicrotask(() => current = false);

        final f = await failure(over().present([hashN(1)]));
        await drain();

        expect(f.kind, RemoteFailureKind.stale);
        expect(wire.dispatched, 0);
      },
    );
  });

  group(
    'presence: a dispatched request is aborted, and its late news ignored',
    () {
      late HoldingClient transport;
      setUp(() => transport = HoldingClient());

      UploaderBlobPresence over({
        Future<void>? cancel,
        UploadTimeouts? timeouts,
      }) => UploaderBlobPresence(
        uploader: ResumableUploader(
          client: StubeClient(
            baseUrl: LibraryWire.origin,
            httpClient: transport,
            bearerToken: () => LibraryWire.bearer,
          ),
          store: InMemoryUploadStateStore(),
          timeouts:
              timeouts ??
              UploadTimeouts(abortGrace: const Duration(milliseconds: 50)),
        ),
        isCurrent: () => current,
        cancel: cancel,
      );

      http.StreamedResponse late200() => http.StreamedResponse(
        Stream.value(
          utf8.encode(
            jsonEncode({
              'present': [
                {'blake3': hashN(1), 'expires_at': '2030-01-02T03:04:05Z'},
              ],
              'absent': <Object>[],
            }),
          ),
        ),
        200,
        headers: {'content-type': 'application/json'},
      );

      test(
        'the cancel completes the transport trigger while the call is held',
        () async {
          final cancel = Completer<void>();
          final presence = over(cancel: cancel.future);

          late RemoteFailure f;
          final errors = await zoneErrors(() async {
            final call = failure(presence.present([hashN(1)]));
            await drain();
            expect(transport.dispatched, 1);
            expect(await completed(transport.triggers.single), isFalse);
            cancel.complete();
            f = await call;
            expect(await completed(transport.triggers.single), isTrue);
            transport.held.single.complete(late200());
            await drain();
          });

          expect(f.kind, RemoteFailureKind.cancelled);
          expect(errors, isEmpty);
          expect(transport.dispatched, 1);
        },
      );

      test(
        'the timeout completes the transport trigger while the call is held',
        () async {
          final presence = over(
            timeouts: UploadTimeouts(
              request: const Duration(milliseconds: 40),
              abortGrace: const Duration(milliseconds: 40),
            ),
          );

          late RemoteFailure f;
          final errors = await zoneErrors(() async {
            f = await failure(presence.present([hashN(1)]));
            expect(await completed(transport.triggers.single), isTrue);
            transport.held.single.complete(late200());
            await drain();
          });

          expect(f.kind, RemoteFailureKind.unavailable);
          expect(errors, isEmpty);
        },
      );

      test('a late error after the abort is not an unhandled error', () async {
        final cancel = Completer<void>();
        final presence = over(cancel: cancel.future);

        late RemoteFailure f;
        final errors = await zoneErrors(() async {
          final call = failure(presence.present([hashN(1)]));
          await drain();
          cancel.complete();
          f = await call;
          transport.held.single.completeError(http.ClientException('late'));
          await drain();
        });

        expect(f.kind, RemoteFailureKind.cancelled);
        expect(errors, isEmpty);
      });
    },
  );
}
