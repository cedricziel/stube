import 'dart:async';

import 'package:flutter_test/flutter_test.dart' show pumpEventQueue;
import 'package:http/http.dart' as http;
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/landing_files_adapter.dart';
import 'package:photos/import/landing_folder.dart';

import 'files_wire_support.dart';
import 'support.dart';

/// A queue, a fake Files server and the real adapter and `LandingFolders`.
final class Landing {
  Landing._(this.queue, this.wire);

  /// A batch `b1` of account `ada` in household `h1`.
  static Future<Landing> open() async {
    final queue = await openQueue();
    await batch(queue);
    return Landing._(queue, FilesWire());
  }

  final ImportQueue queue;
  final FilesWire wire;

  /// What `isCurrent` answers: the run's account, household and ACL epoch.
  bool current = true;

  /// The run's cancellation, when a test makes one.
  Completer<void>? cancel;

  /// A cancellation future made by the test itself, in the zone it runs in.
  Future<void>? cancelFuture;

  final DateTime now = DateTime.utc(2026, 4, 1, 12);

  /// A fresh adapter for one run.
  SdkLandingFiles adapter({Duration? timeout, http.Client? over}) {
    final guard = LandingGuard(
      isCurrent: () => current,
      cancel: cancelFuture ?? cancel?.future,
      timeout: timeout ?? const Duration(seconds: 5),
    );
    final c = wire.clients(guard, over: over);
    return SdkLandingFiles(files: c.files, sharing: c.sharing, guard: guard);
  }

  LandingFolders landing() =>
      LandingFolders(queue: queue, files: adapter(), now: () => now);

  /// A live folder the queue has recorded as the landing folder.
  Future<String> recordedFolder({String? under}) async {
    final id = wire.addFolder('Shared to Stube', parent: under);
    await queue.recordLandingFolder(
      owner: ada,
      householdId: 'h1',
      folderId: id,
      name: 'Shared to Stube',
      now: t0,
    );
    return id;
  }

  Future<void> close() => queue.close();
}

/// The error [call] throws, or null.
Future<Object?> thrownBy(Future<Object?> call) async {
  try {
    await call;
  } on Object catch (e) {
    return e;
  }
  return null;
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

/// An `http.Client` that holds every request until the test answers it.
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
