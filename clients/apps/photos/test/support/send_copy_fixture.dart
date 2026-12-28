import 'dart:async';
import 'dart:io';
import 'dart:ui' show Rect;

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/stube_photos.dart';

import 'app_fixture.dart';

/// A share sheet that records what it was offered and what the file held at that moment.
class FakeSharer implements PhotosCopySharer {
  /// What each call was offered.
  final shared = <({PhotosCopyFile file, List<int> bytes, Rect? origin})>[];

  /// What the sheet answers.
  PhotosCopyShareOutcome outcome = PhotosCopyShareOutcome.completed;

  /// Thrown instead of answering, when set.
  Object? error;

  /// Holds the sheet open until completed, when set.
  Completer<void>? gate;

  /// Where a test keeps the temporary copies, when it needs to say.
  Directory? root;

  /// What each sheet for several copies was offered.
  final sheets = <List<({PhotosCopyFile file, List<int> bytes})>>[];

  @override
  Future<PhotosCopyShareOutcome> shareAll(
    List<PhotosCopyFile> files, {
    Rect? origin,
  }) async {
    sheets.add([
      for (final file in files)
        (file: file, bytes: await File(file.path).readAsBytes()),
    ]);
    await gate?.future;
    final failure = error;
    if (failure != null) throw failure;
    return outcome;
  }

  @override
  Future<PhotosCopyShareOutcome> share(
    PhotosCopyFile file, {
    Rect? origin,
  }) async {
    shared.add((
      file: file,
      bytes: await File(file.path).readAsBytes(),
      origin: origin,
    ));
    await gate?.future;
    final failure = error;
    if (failure != null) throw failure;
    return outcome;
  }
}

/// A photo library that records what it was asked to add and what the file held then.
class FakeSaver implements PhotosCopySaver {
  /// What each call was offered.
  final saved =
      <
        ({
          PhotosCopyFile file,
          List<int> bytes,
          PhotosCopyFile? motion,
          List<int>? motionBytes,
        })
      >[];

  @override
  var pairsLivePhotos = true;

  /// What a save with a motion clip answers with.
  var landed = PhotosCopySaved.livePhoto;

  /// Whether adding is allowed.
  var allowed = true;

  /// Holds the permission prompt open until completed, when set.
  Completer<void>? accessGate;

  /// How many times permission was asked for.
  var accessRequests = 0;

  /// The refusal to throw instead of saving, when set.
  PhotosCopySaveFailure? failure;

  /// Thrown instead of answering after the file was read, as a channel that died would.
  Object? error;

  /// Holds the save open (the device is storing the copy) until completed, when set.
  Completer<void>? gate;

  @override
  Future<bool> requestAccess() async {
    accessRequests++;
    await accessGate?.future;
    return allowed;
  }

  @override
  Future<PhotosCopySaved> save(
    PhotosCopyFile file, {
    PhotosCopyFile? motion,
  }) async {
    saved.add((
      file: file,
      bytes: await File(file.path).readAsBytes(),
      motion: motion,
      motionBytes: motion == null
          ? null
          : await File(motion.path).readAsBytes(),
    ));
    await gate?.future;
    final lost = error;
    if (lost != null) throw lost;
    final refusal = failure;
    if (refusal != null) throw PhotosCopySaveException(refusal);
    return motion == null ? PhotosCopySaved.photo : landed;
  }
}

/// Every path under [root], to prove a send left nothing behind.
List<String> leftovers(Directory root) => root.existsSync()
    ? [for (final e in root.listSync(recursive: true)) e.path]
    : const [];

/// A signed-in session whose tokens never need the network.
Future<AccountSession> sendCopySession(Directory locks) async {
  final server = serverAt(home);
  final tokens = TokenManager.forAccount(
    server: server.origin,
    accountId: subject,
    secrets: FakeSecrets(),
    httpClient: MockClient(
      (_) async => http.Response(
        '{"error":"invalid_grant"}',
        400,
        headers: {'content-type': 'application/json'},
      ),
    ),
    tokenEndpoint: server.metadata!.tokenEndpoint,
    clientId: 'stube-app-photos',
    lockDirectory: locks,
  );
  await tokens.adopt(
    TokenSet(
      accessToken: accessToken,
      refreshToken: refreshToken,
      expiresAt: DateTime.now().add(const Duration(hours: 1)),
      scopes: const ['photos:read'],
    ),
    const SignedInAccount(
      subject: subject,
      sessionId: 'send-copy-session',
      household: 'stube:identity:household:h1',
    ),
    server: server.origin,
  );
  return AccountSession(
    record: AccountRecord(
      server: Uri.parse(home),
      accountId: subject,
      name: 'Synthetic Alex',
    ),
    server: server,
    tokens: tokens,
  );
}
