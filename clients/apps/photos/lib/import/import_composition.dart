import 'dart:async';
import 'dart:io';

import 'package:http/http.dart' as http;
import 'package:stube_core/stube_core.dart'
    show AccountSession, canonicalOrigin;
import 'package:stube_core/upload.dart' show accountUploader;

import 'album_adder.dart';
import 'albums_adapter.dart';
import 'files_links_adapter.dart';
import 'foreground_import.dart';
import 'import_cancellation.dart';
import 'import_linker.dart';
import 'import_planner.dart';
import 'import_queue.dart';
import 'import_upload_state_store.dart';
import 'import_uploader.dart';
import 'landing_files_adapter.dart';
import 'landing_folder.dart';
import 'library_adapters.dart';
import 'server_pace.dart';
import 'share_eligibility.dart';
import 'share_intake.dart';
import 'staged_files.dart';
import 'staging_area.dart';
import 'upload_aborter_adapter.dart';

/// What makes a session the one an import run started under: the account, the
/// household, the token generation and the ACL epoch. Two stamps are equal only
/// when all four are, so any one moving ends every request of the run.
final class ImportSessionStamp {
  /// A stamp of the session as the app reads it now.
  const ImportSessionStamp({
    required this.scope,
    required this.household,
    required this.tokenGeneration,
    required this.aclEpoch,
  });

  /// The server and account.
  final AccountScope scope;

  /// The household the session acts in.
  final String household;

  /// The generation of the account's tokens: a refresh that revoked the old
  /// ones, or a sign-out and sign-in, moves it.
  final int tokenGeneration;

  /// The ACL epoch; a visibility change moves it.
  final int aclEpoch;

  @override
  bool operator ==(Object other) =>
      other is ImportSessionStamp &&
      other.scope == scope &&
      other.household == household &&
      other.tokenGeneration == tokenGeneration &&
      other.aclEpoch == aclEpoch;

  @override
  int get hashCode => Object.hash(scope, household, tokenGeneration, aclEpoch);

  @override
  String toString() => 'ImportSessionStamp(…)';
}

/// The foreground import of one signed-in session, assembled from the real
/// adapters (photos-share-import 4.3f).
///
/// Everything is injected and nothing is read from a global: the session, the
/// generation's [queue] and [area], the app's own state ([read], [bridge],
/// [stamp], [sessionEnded]) and the transports. It is built per session and
/// rebuilt when the session, the household or the generation changes; the
/// owner drops it then. Nothing outside the import library constructs it yet.
///
/// Every adapter is bound to [session] through its `forSession` and asks one
/// of two checks before and after each request:
///
/// - the run's: the session still carries the [stamp] it was built under, this
///   generation's queue and staging still hold (same account, same epoch, not
///   closing), and the run that is going on was not cancelled or signed out
///   ([ForegroundImport.runStopped]). Landing, links, albums, the library
///   lookup, the blob check and the uploader use it, so a user cancel or a
///   sign-out stops each of them at its next dispatch.
/// - the abort's: the same, without the run's cancel and the closing queue,
///   because the abort of an open upload is what a cancel and a sign-out do.
///
/// [sessionEnded] must complete only once the session's teardown is over: it
/// ends the requests that are still in flight, abort included.
///
/// No caller-supplied client carries a request: the library lookup goes through
/// the SDK's session-bound `PhotosLookupClient` over the same guarded
/// [httpClient] as the other adapters.
final class ImportComposition {
  ImportComposition._(this.engine, this.intake, this.isCurrent);

  /// Assembles the import of [session].
  ///
  /// Throws an [ArgumentError] before anything is built, and sends nothing,
  /// when [session]'s own account and server, the account of [stamp], [queue]
  /// and [area] are not all one account, or [queue] and [area] are not of one
  /// generation.
  factory ImportComposition({
    required AccountSession session,
    required ImportQueue queue,
    required StagingArea area,
    required Directory durable,
    required EligibilityReader read,
    required ShareIntakeBridge bridge,
    required http.Client httpClient,
    required http.Client uploadClient,
    required ImportSessionStamp Function() stamp,
    required Future<void> sessionEnded,
    required Future<void> Function(AccountSession session)
    onAuthenticationFailure,
    Duration requestTimeout = const Duration(seconds: 60),
    String Function()? newBatchId,
    Duration watchEvery = const Duration(seconds: 1),
    Future<void> Function()? refreshConditions,
    ServerPace? pace,
    DateTime Function()? now,
  }) {
    // What the server says of its pace is read from every transport of the import and acted on by
    // the engine. A caller that gives none gets the real clock.
    final serverPace = pace ?? ServerPace(now: now);
    final http.Client paced = PacedClient(httpClient, serverPace);
    final started = stamp();
    // The account the session's own record names, spelled as the queue's scope
    // is (the aborter takes its scope the same way).
    final account = AccountScope(
      server: canonicalOrigin(session.record.server).toString(),
      account: session.record.accountId,
    );
    if (account != queue.scope ||
        started.scope != queue.scope ||
        queue.scope != area.scope ||
        queue.epoch != area.epoch) {
      throw ArgumentError(
        'the session, queue and staging are not one generation',
      );
    }
    var ended = false;
    void end() => ended = true;
    unawaited(sessionEnded.then((_) => end(), onError: (Object _) => end()));

    late final ForegroundImport engine;
    bool sessionHolds() => !ended && stamp() == started;
    bool bound() =>
        queue.scope == area.scope &&
        queue.epoch == area.epoch &&
        !queue.isClosing;
    bool runCurrent() => sessionHolds() && bound() && !engine.runStopped;
    // The abort of an open upload is what a cancel and a sign-out do: it must
    // not stop for either.
    bool abortCurrent() =>
        sessionHolds() &&
        queue.scope == area.scope &&
        queue.epoch == area.epoch;

    final files = StagedFiles(area);
    final landingFiles = SdkLandingFiles.forSession(
      session,
      httpClient: paced,
      isCurrent: runCurrent,
      onAuthenticationFailure: onAuthenticationFailure,
      cancel: sessionEnded,
      timeout: requestTimeout,
    );
    final landing = LandingFolders(queue: queue, files: landingFiles, now: now);
    final uploader = accountUploader(
      session: session,
      httpClient: _CurrentClient(
        PacedClient(uploadClient, serverPace),
        runCurrent,
      ),
      isCurrent: runCurrent,
      onAuthenticationFailure: onAuthenticationFailure,
      store: ImportUploadStateStore(queue),
    );
    final library = HttpLibraryLookup.forSession(
      session,
      httpClient: paced,
      isCurrent: runCurrent,
      onAuthenticationFailure: onAuthenticationFailure,
      cancel: sessionEnded,
      timeout: requestTimeout,
    );
    engine = ForegroundImport(
      intake: ShareIntake(
        gate: ShareGate(read: read, area: area, queue: queue, durable: durable),
        bridge: bridge,
        newBatchId: newBatchId,
      ),
      queue: queue,
      area: area,
      planner: ImportPlanner(
        queue: queue,
        source: files,
        library: library,
        blobs: UploaderBlobPresence(
          uploader: uploader,
          isCurrent: runCurrent,
          cancel: sessionEnded,
        ),
      ),
      uploader: ImportUploader(
        queue: queue,
        uploads: ResumableBlobUploads(uploader),
        sources: files,
        now: now,
      ),
      linker: ImportLinker(
        queue: queue,
        now: now,
        files: SdkFilesLinks.forSession(
          session,
          httpClient: paced,
          isCurrent: runCurrent,
          onAuthenticationFailure: onAuthenticationFailure,
          cancel: sessionEnded,
          timeout: requestTimeout,
        ),
        landing: landing,
      ),
      landing: landing,
      cancellation: ImportCancellation(
        queue: queue,
        uploads: SdkUploadAborter.forSession(
          session,
          httpClient: paced,
          isCurrent: abortCurrent,
          cancel: sessionEnded,
        ),
        area: area,
      ),
      albumAdder: AlbumAdder(
        queue: queue,
        library: library,
        now: now,
        albums: SdkAlbums.forSession(
          session,
          httpClient: paced,
          isCurrent: runCurrent,
          onAuthenticationFailure: onAuthenticationFailure,
          cancel: sessionEnded,
          timeout: requestTimeout,
        ),
      ),
      library: library,
      watchEvery: watchEvery,
      refreshConditions: refreshConditions,
      now: now,
      pace: serverPace,
    );
    return ImportComposition._(engine, engine.intake, runCurrent);
  }

  /// The import itself.
  final ForegroundImport engine;

  /// Stages a share the platform holds; the engine confirms and runs it.
  final ShareIntake intake;

  /// Whether the requests of the run that is going on may still be sent: the
  /// check every adapter makes. The owner drops a composition that says no.
  final bool Function() isCurrent;
}

// Sends a request only while the run holds. The SDK uploader asks `isCurrent`
// for a token, but it would still send a chunk without one; this is the look
// before each request that the guarded adapters make for themselves.
final class _CurrentClient extends http.BaseClient {
  _CurrentClient(this._inner, this._current);

  final http.Client _inner;
  final bool Function() _current;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) {
    if (!_current()) throw http.ClientException('the run is no longer current');
    return _inner.send(request);
  }
}
