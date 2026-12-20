import 'dart:async';

import 'package:http/http.dart' as http;
import 'package:stube_core/stube_core.dart'
    show AccountSession, canonicalOrigin;
import 'package:stube_core/upload.dart'
    show UploadCancelKind, UploadCancelResult, UploadCanceller;

import '../backup/account_scope.dart';
import 'import_cancellation.dart';
import 'landing_files_adapter.dart' show LandingGuard;
import 'remote_access.dart';

/// [UploadAborter] over the SDK's [UploadCanceller]: `DELETE /api/v1/uploads/{id}`
/// (`cancelUpload`; `stube-blobs` `upload.rs`, handler `cancel`).
///
/// It is not built anywhere in the app yet: nothing sends a request through it
/// until a later change wires it into a cancel and a sign-out.
///
/// One [abort] is exactly one request. [ImportCancellation] bounds each abort and
/// all of them together and counts a thrown failure as "not aborted", so this
/// adapter never retries, never waits out a `Retry-After` (it reports it), never
/// follows a redirect and never refreshes a token: a cancel is the end of a run,
/// and the server drops an upload nobody finished by itself. The answers:
///
/// - `204`, and the exact `404 urn:stube:problem:not-found` (the server holds no
///   open upload of this account under that id, so nothing is left to abort), are
///   done: [abort] returns.
/// - Everything else throws: `403` is [RemoteAccessDenied], `401` is
///   [RemoteFailureKind.unauthenticated], `429` is [RemoteFailureKind.rateLimited]
///   with the server's wait, a path that is not an upload route of this server is
///   [RemoteFailureKind.invalidInput] (nothing is sent), and the rest, including a
///   timeout and a dropped connection, is [RemoteFailureKind.unavailable]. A run
///   that was cancelled or is no longer current is [RemoteFailureKind.cancelled]
///   or [RemoteFailureKind.stale]; the answer, if any, is dropped.
///
/// Repeating an abort is safe: after a `204` the next `DELETE` is a `404`.
///
/// Limit: [ImportQueue.cancelBatch] clears an item's upload path in the same
/// transaction that returns it, so a crash before the `DELETE` loses the path.
/// The server's own expiry of an unfinished upload then reclaims the reservation;
/// this change adds no persistence for it.
///
/// [forSession] is the one way to build it: the SDK canceller is made over one
/// session and under one [LandingGuard], so a caller cannot leave a request
/// unguarded or mix two sessions. The guard sits under the request and every
/// call also looks at it before and after, and a failure is read only after
/// that look.
final class SdkUploadAborter implements UploadAborter {
  SdkUploadAborter._(this.scope, this._canceller, this._guard);

  /// The aborter for one run of [session]'s account.
  ///
  /// The request goes to the session's own server with its token over
  /// [httpClient], and is not sent once [isCurrent] says the run no longer holds:
  /// it is asked before and after, so it must compose the account, household,
  /// token generation and ACL epoch of the run. [cancel] is the end of the run (a
  /// cancel or a sign-out as a whole: it ends the request in flight and stops any
  /// later one) and completes with a value or an error; it must not be the signal
  /// of one batch, which fires when its cancel starts. One request may take
  /// [timeout].
  factory SdkUploadAborter.forSession(
    AccountSession session, {
    required http.Client httpClient,
    required bool Function() isCurrent,
    required Future<void> cancel,
    Duration timeout = const Duration(seconds: 10),
  }) {
    final guard = LandingGuard(
      isCurrent: isCurrent,
      cancel: cancel,
      timeout: timeout,
    );
    return SdkUploadAborter._(
      AccountScope(
        server: canonicalOrigin(session.record.server).toString(),
        account: session.record.accountId,
      ),
      UploadCanceller.forSession(
        session,
        httpClient: guard.wrap(httpClient),
        isCurrent: isCurrent,
      ),
      guard,
    );
  }

  @override
  final AccountScope scope;

  final UploadCanceller _canceller;
  final LandingGuard _guard;

  @override
  Future<void> abort(String uploadPath) async {
    await _guard.settle();
    _guard.check();
    final UploadCancelResult result;
    try {
      result = await _canceller.cancel(uploadPath);
    } on ArgumentError {
      throw const RemoteFailure(kind: RemoteFailureKind.invalidInput);
    }
    _guard.check();
    if (result.done) return;
    throw _failure(result);
  }

  static Object _failure(UploadCancelResult result) {
    switch (result.kind) {
      case UploadCancelKind.stale:
        return const RemoteFailure(kind: RemoteFailureKind.stale);
      case UploadCancelKind.noToken:
        return const RemoteFailure(kind: RemoteFailureKind.unauthenticated);
      case UploadCancelKind.refused:
        return switch (result.status) {
          403 => const RemoteAccessDenied(),
          401 => const RemoteFailure(kind: RemoteFailureKind.unauthenticated),
          429 => RemoteFailure(
            kind: RemoteFailureKind.rateLimited,
            retryAfter: result.retryAfter,
          ),
          _ => const RemoteFailure(),
        };
      case UploadCancelKind.failed:
      case UploadCancelKind.cancelled:
      case UploadCancelKind.notOpen:
        return const RemoteFailure();
    }
  }
}
