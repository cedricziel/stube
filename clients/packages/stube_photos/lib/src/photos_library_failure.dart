import 'package:stube_core/stube_core.dart';

import 'photos_library_status.dart';

/// The Library request that failed; a not-found answer means something
/// different for the index and for a month.
///
/// A month with no assets is a 200 with no items, not an error; screen
/// integration handles that empty result, not this mapper.
enum PhotosLibraryRequest {
  /// The bucket index.
  bucketIndex,

  /// One month's contents.
  month,
}

/// What the Library does about a failed request.
sealed class PhotosLibraryFailure {
  const PhotosLibraryFailure();
}

/// Show [status]; when [clearsLibrary] the caller drops this session's visible
/// Library data first.
final class PhotosLibraryShowStatus extends PhotosLibraryFailure {
  /// Creates the result.
  const PhotosLibraryShowStatus(this.status, {this.clearsLibrary = false});

  /// What to show.
  final PhotosLibraryStatus status;

  /// Whether visible Library data must be dropped first.
  final bool clearsLibrary;
}

/// Library-scoped reauthentication; never sign out (the client already
/// reported it through `onReauthenticationRequired`).
final class PhotosLibraryReauthenticate extends PhotosLibraryFailure {
  /// Creates the result.
  const PhotosLibraryReauthenticate();
}

/// A month answered not-found, so Photos is not available for it to this
/// caller; the caller revalidates the bucket index instead of retrying the
/// month, and the index then surfaces [PhotosLibraryDisabled] if it also
/// answers not-found.
final class PhotosLibraryRefreshIndex extends PhotosLibraryFailure {
  /// Creates the result.
  const PhotosLibraryRefreshIndex();
}

/// A late result for a replaced session or refresh generation; show nothing.
final class PhotosLibraryIgnore extends PhotosLibraryFailure {
  /// Creates the result.
  const PhotosLibraryIgnore();
}

final _traceId = RegExp(r'^[A-Za-z0-9._:-]{1,64}$');

/// Maps an error thrown by a Library request to what the Library does next.
///
/// Problems are decided by `type`, never by status alone. A [StateError] is
/// taken to mean the client's replaced-session or stale-generation guard, the
/// only place it throws one. Server titles, details and extensions never reach
/// the screen; only the type, status, Retry-After and a well-formed trace id
/// survive, with app-owned copy.
PhotosLibraryFailure photosLibraryFailure(
  Object error, {
  required PhotosLibraryRequest request,
}) {
  if (error is StateError) return const PhotosLibraryIgnore();
  if (error is! StubeProblem) {
    return PhotosLibraryShowStatus(
      PhotosLibraryRetryable(
        const StubeProblem(
          type: 'urn:stube:problem:unavailable',
          title: "Can't reach your server",
          status: 503,
          detail: 'Check your connection and try again.',
        ),
      ),
    );
  }
  switch (error.type) {
    case 'urn:stube:problem:unauthenticated':
      return const PhotosLibraryReauthenticate();
    case 'urn:stube:problem:forbidden':
      return PhotosLibraryShowStatus(
        PhotosLibraryDenied(
          _safe(
            error,
            'No access to Photos',
            'Ask a household admin for access.',
          ),
        ),
        clearsLibrary: true,
      );
    case 'urn:stube:problem:photos:library-too-large':
      return PhotosLibraryShowStatus(
        PhotosLibraryTooLarge(
          _safe(
            error,
            'Library too large',
            'This library has more photos than the app can show.',
          ),
        ),
      );
    case 'urn:stube:problem:not-found':
      return request == PhotosLibraryRequest.bucketIndex
          ? const PhotosLibraryShowStatus(
              PhotosLibraryDisabled(),
              clearsLibrary: true,
            )
          : const PhotosLibraryRefreshIndex();
    case 'urn:stube:problem:rate-limited':
      return _retryable(error, 'Too many requests', 'Try again in a moment.');
    case 'urn:stube:problem:unavailable':
      return _retryable(
        error,
        'Photos is unavailable',
        'Try again in a moment.',
      );
    case 'urn:stube:problem:conflict':
      // The problem view never shows Retry for this type, so the status
      // carries an RFC 9457 `about:blank` problem that it will.
      return PhotosLibraryShowStatus(
        PhotosLibraryRetryable(
          _safe(
            error,
            'Your library changed',
            'Try again to load the latest version.',
            type: 'about:blank',
          ),
        ),
      );
    default:
      return _retryable(error, 'Something went wrong', 'Try again.');
  }
}

PhotosLibraryShowStatus _retryable(
  StubeProblem error,
  String title,
  String detail,
) => PhotosLibraryShowStatus(
  PhotosLibraryRetryable(_safe(error, title, detail)),
);

StubeProblem _safe(
  StubeProblem error,
  String title,
  String detail, {
  String? type,
}) {
  final trace = error.extensions['trace_id'];
  return StubeProblem(
    type: type ?? error.type,
    title: title,
    status: error.status,
    detail: detail,
    retryAfter: error.retryAfter,
    extensions: trace is String && _traceId.hasMatch(trace)
        ? {'trace_id': trace}
        : const {},
  );
}
