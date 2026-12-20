import 'dart:async';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart' show pumpEventQueue;
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/landing_files_adapter.dart';
import 'package:photos/import/landing_folder.dart';
import 'package:stube_core/stube_core.dart';

import '../support/app_fixture.dart' show FakeSecrets;
import 'files_wire_support.dart';
import 'support.dart';

/// The token every request of the session carries.
const sessionToken = 'session-token-4711';

/// A signed-in session on `https://home.example` with [sessionToken], and the
/// directory its token lock lives in (the caller deletes it).
Future<(AccountSession, Directory)> openSession() async {
  final dir = await Directory.systemTemp.createTemp('landing-files');
  final origin = Uri.parse('https://home.example');
  final tokens = TokenManager.forAccount(
    secrets: FakeSecrets(),
    accountId: 'stube:identity:account:ada',
    server: origin,
    tokenEndpoint: origin.resolve('/token'),
    clientId: 'stube-app-photos',
    lockDirectory: dir,
    httpClient: MockClient((_) async => http.Response('{}', 500)),
  );
  await tokens.adopt(
    TokenSet(
      accessToken: sessionToken,
      refreshToken: 'refresh-token',
      expiresAt: DateTime.now().add(const Duration(hours: 1)),
      scopes: const ['openid'],
    ),
    const SignedInAccount(
      subject: 'stube:identity:account:ada',
      sessionId: 'session-1',
    ),
    server: origin,
  );
  final session = AccountSession(
    record: AccountRecord(
      server: origin,
      accountId: 'stube:identity:account:ada',
      household: 'stube:core:household:01a26f42-61de-7532-a567-24ef9be60008',
    ),
    server: Server(
      origin: origin,
      info: ServerInfo(name: 'Home', version: '1', modules: const {}),
    ),
    tokens: tokens,
  );
  return (session, dir);
}

/// A queue, a fake Files server and the real adapter and `LandingFolders`.
final class Landing {
  Landing._(this.queue, this.wire, this.session, this._dir);

  /// A batch `b1` of account `ada` in household `h1`.
  static Future<Landing> open() async {
    final queue = await openQueue();
    await batch(queue);
    final (session, dir) = await openSession();
    return Landing._(queue, FilesWire(), session, dir);
  }

  final ImportQueue queue;
  final FilesWire wire;

  /// The one signed-in session every request of the adapter is for.
  final AccountSession session;
  final Directory _dir;

  /// How often the session reported that it no longer holds.
  int authenticationFailures = 0;

  /// How often the run was asked whether it is still current.
  int asked = 0;

  /// What `isCurrent` answers: the run's account, household and ACL epoch.
  bool current = true;

  /// The run's cancellation, when a test makes one.
  Completer<void>? cancel;

  /// A cancellation future made by the test itself, in the zone it runs in.
  Future<void>? cancelFuture;

  final DateTime now = DateTime.utc(2026, 4, 1, 12);

  /// A fresh adapter for one run, built the way the app builds it: from the
  /// one session, over [over] or the fake server.
  SdkLandingFiles adapter({Duration? timeout, http.Client? over}) =>
      SdkLandingFiles.forSession(
        session,
        httpClient: over ?? wire.client,
        isCurrent: () {
          asked++;
          return current;
        },
        onAuthenticationFailure: (_) async => authenticationFailures++,
        cancel: cancelFuture ?? cancel?.future,
        timeout: timeout ?? const Duration(hours: 1),
      );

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

  Future<void> close() async {
    await queue.close();
    await _dir.delete(recursive: true);
  }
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
