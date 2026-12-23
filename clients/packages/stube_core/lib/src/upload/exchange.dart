import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';

import '../token_manager.dart' show SignOutBlocked, SignOutSecretFailure;
import 'abort.dart';
import 'failure.dart';
import 'upload_source.dart';
import 'wire.dart';

/// The `scope` member of a problem when it is a string; the failure keeps it only if known.
String? _scopeOf(Object? value) => value is String ? value : null;

/// A failure on its way out of the uploader.
final class UploadStop implements Exception {
  /// Stops with [failure]; [unauthenticated] marks a `401` the server gave for a token.
  const UploadStop(
    this.failure, {
    this.unauthenticated = false,
    this.fromHandoff = false,
  });

  /// What to report.
  final UploadFailure failure;

  /// Whether the server refused the token (a `401 unauthenticated`), the only failure
  /// that asks the session probe whether the account is still signed in.
  final bool unauthenticated;

  /// Whether a [ChunkHandoff] ended the call with [failure]. It is the transport's own word,
  /// not an HTTP answer, so the call never retries or starts over because of it.
  final bool fromHandoff;
}

UploadStop _stop(UploadFailureKind kind) => UploadStop(UploadFailed(kind));

/// The server answered outside the protocol.
final violation = _stop(UploadFailureKind.contractViolation);

const _digestMismatchType = 'urn:stube:problem:blobs:digest-mismatch';
const _unauthenticatedType = 'urn:stube:problem:unauthenticated';

const _conflictType = 'urn:stube:problem:conflict';

/// Turns a response that is not the expected success into a failure.
///
/// A `409` says what to do by its problem type: the append lock of the core
/// (`urn:stube:problem:conflict`) is [UploadFailureKind.busy], and any other, such as a
/// mismatching offset or a completed upload, is [UploadFailureKind.offsetMismatch], which
/// a `HEAD` settles. A `409` for a [creation] has no upload to ask about, so it is the
/// server's own failure.
Never refuseAnswer(http.Response response, {bool creation = false}) {
  final status = response.statusCode;
  final problem = StubeProblem.fromResponse(response);
  final kind = switch (status) {
    >= 200 && < 300 => UploadFailureKind.contractViolation,
    401 => UploadFailureKind.authRetry,
    403 => UploadFailureKind.forbidden,
    409 when creation => UploadFailureKind.server,
    409 when problem.type == _conflictType => UploadFailureKind.busy,
    409 => UploadFailureKind.offsetMismatch,
    404 || 410 => UploadFailureKind.uploadGone,
    413 => UploadFailureKind.payloadTooLarge,
    _ when problem.type == _digestMismatchType =>
      UploadFailureKind.digestMismatch,
    _ => UploadFailureKind.server,
  };
  throw kind == UploadFailureKind.server
      ? UploadStop(
          UploadServerFailure(
            status: status,
            problemType: problem.type,
            retryAfter: parseRetryAfter(response.headers['retry-after']),
            scope: status == 507 ? _scopeOf(problem.extensions['scope']) : null,
          ),
        )
      : UploadStop(
          UploadFailed(
            kind,
            maxSize: kind == UploadFailureKind.payloadTooLarge
                ? parseMaxSize(response.headers['upload-limit'])
                : null,
          ),
          unauthenticated:
              status == 401 && problem.type == _unauthenticatedType,
        );
}

/// The `Location` of a created upload, which must be the server's upload route; the
/// response must carry exactly one `max-size` and it must admit [size] bytes, or no byte
/// is sent.
///
/// A fresh creation starts at offset 0 ([trustOffset]); the replay of an earlier one
/// says nothing about where the upload is now.
String verifyCreated(
  http.Response response, {
  required int size,
  required bool trustOffset,
}) {
  if (response.statusCode != 201) refuseAnswer(response, creation: true);
  final location = response.headers['location'];
  if (location == null || !isUploadRoute(location)) throw violation;
  if (trustOffset && parseUploadInt(response.headers['upload-offset']) != 0) {
    throw violation;
  }
  final maxSize = parseMaxSize(response.headers['upload-limit']);
  if (maxSize == null) throw violation;
  if (maxSize < size) {
    throw UploadStop(
      UploadFailed(UploadFailureKind.payloadTooLarge, maxSize: maxSize),
    );
  }
  return location;
}

/// The append sizes an `Upload-Limit` advertises; a malformed or inconsistent one is a
/// contract violation, so no byte is sent under it.
({int? min, int? max}) verifyAppendSizes(http.Response response) =>
    parseAppendSizes(response.headers['upload-limit']) ?? (throw violation);

/// The limits a `HEAD` answer advertises, held to what a creation must say: exactly one
/// `max-size` that admits [size] bytes and consistent append sizes. An answer without
/// `Upload-Limit` advertises none and is accepted: the result is null, and the limits
/// already known stay.
({int? min, int? max})? verifyHeadLimits(http.Response response, int size) {
  final limit = response.headers['upload-limit'];
  if (limit == null) return null;
  final maxSize = parseMaxSize(limit);
  if (maxSize == null || maxSize < size) throw violation;
  return verifyAppendSizes(response);
}

/// The offset the server holds, from a `HEAD` answer.
int verifyHead(http.Response response, int size) {
  if (response.statusCode != 200 && response.statusCode != 204) {
    refuseAnswer(response);
  }
  final offset = parseUploadInt(response.headers['upload-offset']);
  final complete = parseUploadComplete(response.headers['upload-complete']);
  final length = response.headers['upload-length'];
  if (offset == null || complete == null || offset > size) throw violation;
  if (length != null && parseUploadInt(length) != size) throw violation;
  if (complete && offset != size) throw violation;
  return offset;
}

/// The offset an append that is not the last one reports, which must be [expected].
int verifyAppended(http.Response response, int expected) {
  if (response.statusCode != 204) refuseAnswer(response);
  final offset = parseUploadInt(response.headers['upload-offset']);
  if (offset == null ||
      parseUploadComplete(response.headers['upload-complete']) != false) {
    throw violation;
  }
  if (offset != expected) throw _stop(UploadFailureKind.offsetMismatch);
  return offset;
}

/// The completion a final append (or its replay) answers, which must describe the
/// content the caller asked for.
BlobUploadCompletion verifyCompleted(
  http.Response response,
  String blake3,
  int size,
) {
  if (response.statusCode != 201) refuseAnswer(response);
  if (parseUploadComplete(response.headers['upload-complete']) != true ||
      parseUploadInt(response.headers['upload-offset']) != size) {
    throw violation;
  }
  final BlobUploadCompletion completion;
  try {
    completion = BlobUploadCompletion.fromJson(
      jsonDecode(utf8.decode(response.bodyBytes)) as Map<String, dynamic>,
    );
  } on Object {
    throw violation;
  }
  if (completion.blake3 != blake3) {
    throw _stop(UploadFailureKind.digestMismatch);
  }
  if (completion.size != size) throw violation;
  return completion;
}

/// The completion that the server replays for a creation retried after the upload finished:
/// a `201` that names the upload route and describes the content the caller asked for.
BlobUploadCompletion verifyReplayedCompletion(
  http.Response response,
  String blake3,
  int size,
) {
  final location = response.headers['location'];
  if (response.statusCode == 201 &&
      (location == null || !isUploadRoute(location))) {
    throw violation;
  }
  return verifyCompleted(response, blake3, size);
}

/// Runs [request], reporting what goes wrong as a stop that carries no exception text.
///
/// When [guard] saw the source fail, that is the reason, whatever the transport threw. An
/// aborted request is `cancelled` when [cancelled] says the caller asked for it and
/// `timedOut` otherwise; every other error that escapes is mapped, none is passed on.
///
/// An answer that arrives after the caller cancelled, inside the abort grace, is used only
/// when [confirmsSuccess] says it is a success the server confirmed and nothing is left to
/// do for it (the blob is present, the upload is complete): a cancel never turns that into
/// a failure. Any other answer, failures included, ends the call `cancelled`.
Future<T> callUpload<T>(
  Future<T> Function() request, {
  SourceGuard? guard,
  RequestAbort? abort,
  bool Function(T answer)? confirmsSuccess,
}) async {
  try {
    final pending = request();
    final answer = await (abort == null
        ? pending
        : Future.any([pending, abort.gaveUp]));
    if (abort == null ||
        !abort.fired ||
        !abort.byCaller ||
        (confirmsSuccess?.call(answer) ?? false)) {
      return answer;
    }
    // An answer the cancel makes useless: the call ends below, once the abort is disposed.
  } on Object catch (error) {
    final sourceFailure = guard?.failure;
    if (sourceFailure != null) throw UploadStop(sourceFailure);
    // An abort that fired ends the request, whatever shape the transport gives its error.
    // So does any failure that reaches the call after the caller cancelled, whether the
    // transport or the auth handler's path (a refused token, a step-up, a sign-out) threw
    // it: the caller asked to stop, and no answer after that is acted on.
    final aborted =
        error is http.RequestAbortedException ||
        ((abort?.fired ?? false) &&
            (abort!.byCaller ||
                error is http.ClientException ||
                error is IOException));
    if (aborted) {
      // The caller's cancellation may still be on its way to the flag that tells it apart.
      await Future<void>.delayed(Duration.zero);
      throw (abort?.byCaller ?? false)
          ? _stop(UploadFailureKind.cancelled)
          : _stop(UploadFailureKind.timedOut);
    }
    throw switch (error) {
      StubeProblem(
        :final status,
        :final type,
        :final retryAfter,
        :final extensions,
      ) =>
        type == _unauthenticatedType
            ? const UploadStop(
                UploadFailed(UploadFailureKind.authRetry),
                unauthenticated: true,
              )
            : type == 'urn:stube:problem:step-up-required'
            ? _stop(UploadFailureKind.authRetry)
            : status == 403
            ? _stop(UploadFailureKind.forbidden)
            : UploadStop(
                UploadServerFailure(
                  status: status,
                  problemType: type,
                  retryAfter: retryAfter,
                  scope: status == 507 ? _scopeOf(extensions['scope']) : null,
                ),
              ),
      // A sign-out the client started after a second `401` and the account could not
      // finish: a revocation the server confirmed is a signed-out account, anything else
      // leaves the session probe to say.
      SignOutSecretFailure(revoked: true) => _stop(
        UploadFailureKind.signInRequired,
      ),
      SignOutSecretFailure() || SignOutBlocked() => const UploadStop(
        UploadFailed(UploadFailureKind.authRetry),
        unauthenticated: true,
      ),
      // `IOClient` wraps socket and HTTP errors in a `ClientException`, but a failed
      // handshake or certificate check passes through as it is.
      TlsException() => _stop(UploadFailureKind.transportSecurity),
      http.ClientException() ||
      TimeoutException() ||
      IOException() => _stop(UploadFailureKind.network),
      _ => violation,
    };
  } finally {
    abort?.dispose();
  }
  throw _stop(UploadFailureKind.cancelled);
}

/// Ends a request body whose source failed; it carries no text.
final class _SourceStopped implements Exception {
  const _SourceStopped();
}

/// Reads one source for one request and records why it stopped, so that whatever the
/// transport then throws (it may embed bytes) is never reported.
final class SourceGuard {
  /// Why the source stopped, once it did.
  UploadFailure? failure;

  /// Called when the transport starts to pull the body and each time the source yields
  /// bytes: the body is moving.
  void Function()? onProgress;

  /// Called once the last byte of the body is with the transport.
  void Function()? onHandedOver;

  /// The [length] bytes of [source] from [offset]; the body fails with
  /// [UploadFailureKind.sourceChanged] when the source closes before [length] or yields a
  /// chunk that crosses it.
  ///
  /// A body of [length] zero ends at once and the source is not opened. Otherwise it ends,
  /// and the source is let go of, as soon as exactly [length] bytes have come: whatever the source would yield next is never read, so a source that never closes
  /// after its last byte cannot hold the request open, and one that yields more is not
  /// noticed.
  ///
  /// The body ends once, whatever order the source's events come in and even when it
  /// delivers them inside `listen`; a source whose cancel fails does not change the outcome
  /// and the failure is not kept. Cancelling the stream cancels the source's own
  /// subscription at once, even while the source is silent: an aborted request must not
  /// leave a file open.
  Stream<List<int>> bind(UploadSource source, int offset, int length) {
    var seen = 0;
    var ended = false;
    StreamSubscription<List<int>>? subscription;
    late final StreamController<List<int>> out;

    var released = false;

    /// Lets go of the source once it is held, whatever its cancel does.
    Future<void> letGo() async {
      if (subscription == null || released) return;
      released = true;
      try {
        await subscription?.cancel();
      } on Object {
        // The outcome is decided; what the source says about closing is not kept.
      }
    }

    /// Ends the body once: a later event of any kind is ignored.
    bool end() {
      if (ended) return false;
      ended = true;
      unawaited(letGo());
      return true;
    }

    void stop(UploadFailureKind kind) {
      if (!end()) return;
      failure ??= UploadFailed(kind);
      out
        ..addError(const _SourceStopped())
        ..close();
    }

    out = StreamController<List<int>>(
      onListen: () {
        onProgress?.call();
        if (length == 0) {
          // Nothing to read: the body is complete before the source is opened, as a source
          // that closes without a data event, or never, could not end it.
          if (end()) {
            onHandedOver?.call();
            unawaited(out.close());
          }
          return;
        }
        try {
          subscription = source
              .open(offset, length)
              .listen(
                (chunk) {
                  if (ended) return;
                  seen += chunk.length;
                  if (seen > length) {
                    stop(UploadFailureKind.sourceChanged);
                  } else {
                    onProgress?.call();
                    out.add(chunk);
                    if (seen == length && end()) {
                      // Every declared byte is with the transport: the body ends here,
                      // whether or not the source would ever close.
                      onHandedOver?.call();
                      unawaited(out.close());
                    }
                  }
                },
                onError: (Object _) => stop(UploadFailureKind.sourceUnreadable),
                onDone: () {
                  if (seen < length) {
                    stop(UploadFailureKind.sourceChanged);
                  } else if (end()) {
                    onHandedOver?.call();
                    unawaited(out.close());
                  }
                },
              );
          // A source that delivered inside `listen` ended the body before it was held.
          if (ended) unawaited(letGo());
        } on Object {
          stop(UploadFailureKind.sourceUnreadable);
        }
      },
      onPause: () => subscription?.pause(),
      onResume: () => subscription?.resume(),
      onCancel: () {
        ended = true;
        return letGo();
      },
    );
    return out.stream;
  }
}
