import 'dart:async';
import 'dart:convert';

import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';

import 'failure.dart';
import 'upload_source.dart';
import 'wire.dart';

/// A failure on its way out of the uploader.
final class UploadStop implements Exception {
  /// Stops with [failure].
  const UploadStop(this.failure);

  /// What to report.
  final UploadFailure failure;
}

UploadStop _stop(UploadFailureKind kind) => UploadStop(UploadFailed(kind));

/// The server answered outside the protocol.
final violation = _stop(UploadFailureKind.contractViolation);

const _digestMismatchType = 'urn:stube:problem:blobs:digest-mismatch';

/// Turns a response that is not the expected success into a failure.
Never refuseAnswer(http.Response response) {
  final status = response.statusCode;
  final problem = StubeProblem.fromResponse(response);
  final kind = switch (status) {
    >= 200 && < 300 => UploadFailureKind.contractViolation,
    409 => UploadFailureKind.offsetMismatch,
    404 || 410 => UploadFailureKind.uploadGone,
    413 => UploadFailureKind.payloadTooLarge,
    _ when problem.type == _digestMismatchType =>
      UploadFailureKind.digestMismatch,
    _ => UploadFailureKind.server,
  };
  throw kind == UploadFailureKind.server
      ? UploadStop(
          UploadServerFailure(status: status, problemType: problem.type),
        )
      : _stop(kind);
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
  if (response.statusCode != 201) refuseAnswer(response);
  final location = response.headers['location'];
  if (location == null || !isUploadRoute(location)) throw violation;
  if (trustOffset && parseUploadInt(response.headers['upload-offset']) != 0) {
    throw violation;
  }
  final maxSize = parseMaxSize(response.headers['upload-limit']);
  if (maxSize == null) throw violation;
  if (maxSize < size) throw _stop(UploadFailureKind.payloadTooLarge);
  return location;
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
/// When [guard] saw the source fail, that is the reason, whatever the transport threw.
Future<T> callUpload<T>(
  Future<T> Function() request, {
  SourceGuard? guard,
}) async {
  try {
    return await request();
  } on Object catch (error) {
    final sourceFailure = guard?.failure;
    if (sourceFailure != null) throw UploadStop(sourceFailure);
    throw switch (error) {
      StubeProblem(:final status, :final type) => UploadStop(
        UploadServerFailure(status: status, problemType: type),
      ),
      TimeoutException() => _stop(UploadFailureKind.timedOut),
      http.ClientException() => _stop(UploadFailureKind.network),
      _ => error,
    };
  }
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

  /// The [length] bytes of [source] from [offset], failing when the source yields more
  /// or fewer.
  Stream<List<int>> bind(UploadSource source, int offset, int length) async* {
    var seen = 0;
    try {
      await for (final chunk in source.open(offset, length)) {
        seen += chunk.length;
        if (seen > length) throw const _SourceStopped();
        yield chunk;
      }
    } on _SourceStopped {
      failure = const UploadFailed(UploadFailureKind.sourceChanged);
      rethrow;
    } on Object {
      failure = const UploadFailed(UploadFailureKind.sourceUnreadable);
      throw const _SourceStopped();
    }
    if (seen < length) {
      failure = const UploadFailed(UploadFailureKind.sourceChanged);
      throw const _SourceStopped();
    }
  }
}
