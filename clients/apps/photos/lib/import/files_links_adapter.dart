import 'dart:async';

import 'package:http/http.dart' as http;
import 'package:stube_core/stube_core.dart'
    show
        AccountSession,
        FilesAnswerMalformed,
        FilesBackupClient,
        FilesNode,
        StubeProblem;
import 'package:stube_core/upload.dart'
    show UploadFailed, UploadFailureKind, UploadServerFailure;

import 'files_links.dart';
import 'landing_files_adapter.dart' show LandingGuard;
import 'remote_access.dart';

const _nameConflict = 'urn:stube:problem:files:name-conflict';
const _notFound = 'urn:stube:problem:not-found';

/// The most children one page asks for: the server's own bound
/// (`MAX_LIMIT` in `stube-sdk` `page.rs`), so a listing takes the fewest pages.
const _pageLimit = 200;

const _uuid = '[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}';
final _folderId = RegExp('^stube:files:folder:$_uuid\$');
final _nodeId = RegExp('^stube:files:(file|folder):$_uuid\$');
final _hash = RegExp(r'^[0-9a-f]{64}$');

// What a header value may hold: visible ASCII without the quote and the
// backslash the structured-field string would have to escape.
final _key = RegExp(r'^[\x21\x23-\x5B\x5D-\x7E]{1,128}$');

/// [FilesLinks] over the SDK's [FilesBackupClient].
///
/// The wire (all under the account's own server): `POST /api/files/v1/files`
/// with `{parent, name, blob, media_type, on_conflict}` and an
/// `Idempotency-Key` (`stube-files` `uploads.rs` `NewFile`: no `modified_at`,
/// the server's own time is the file's), `GET /api/files/v1/nodes/{uuid}` and
/// `GET /api/files/v1/folders/{uuid}/children?cursor=&limit=` (a page always
/// says `next_cursor`, null on the last).
///
/// [SdkFilesLinks.forSession] is the one way to build it: both reads and the
/// create go through one client under one [LandingGuard], so the run is asked
/// before and after every request, including the SDK's own re-send of a create
/// (same key, same bytes) after a `409` or a dropped connection.
///
/// A create answers [LinkCreated] only for a `2xx` that is a file in the
/// requested folder holding the requested bytes, and [LinkConflict] only for
/// the exact `409 files:name-conflict` that names what holds the name. Every
/// other answer or fault is a [LinkRejected] that says what it was and nothing
/// of what the server wrote. A listing that cannot be read to its end is
/// [ChildrenPage.truncated], never an empty one. The node a conflict names is
/// read only while its visible parent is the folder the create asked for; a
/// node moved out since, or answered without a parent, is
/// [RemoteAccessDenied], never a node to link to.
final class SdkFilesLinks implements FilesLinks {
  /// The adapter for one run of [session]'s account.
  ///
  /// Requests go to the session's own server with its token over
  /// [httpClient], and none is sent once [isCurrent] says the run no longer
  /// holds: it is asked before and after every request, so it must compose the
  /// account, household, token generation, ACL epoch and policy of the run.
  /// [cancel] ends the run when it completes, with a value or an error; one
  /// request may take [timeout].
  factory SdkFilesLinks.forSession(
    AccountSession session, {
    required http.Client httpClient,
    required bool Function() isCurrent,
    required Future<void> Function(AccountSession session)
    onAuthenticationFailure,
    Future<void>? cancel,
    Duration timeout = const Duration(seconds: 60),
  }) {
    final guard = LandingGuard(
      isCurrent: isCurrent,
      cancel: cancel,
      timeout: timeout,
    );
    return SdkFilesLinks._(
      FilesBackupClient.forSession(
        session,
        httpClient: guard.wrap(httpClient),
        isCurrent: isCurrent,
        onAuthenticationFailure: onAuthenticationFailure,
      ),
      guard,
    );
  }

  SdkFilesLinks._(this._files, this._guard);

  final FilesBackupClient _files;
  final LandingGuard _guard;

  // The folder each name conflict was asked for, by the node that held the
  // name: what a later read of that node must still be in.
  final Map<String, String> _askedIn = {};

  // One call: the run is looked at before and after, and a fault is read only
  // after that look, so a run that is over reports why, never what the server
  // said.
  Future<T> _run<T>(Future<T> Function() call) async {
    await _guard.settle();
    _guard.check();
    final T answer;
    try {
      answer = await call();
    } on Object {
      _guard.check();
      rethrow;
    }
    _guard.check();
    return answer;
  }

  @override
  Future<LinkResponse> createFile(
    CreateFileRequest request, {
    required String idempotencyKey,
  }) async {
    if (!_folderId.hasMatch(request.parent) ||
        !_hash.hasMatch(request.blob) ||
        request.name.isEmpty ||
        !_key.hasMatch(idempotencyKey)) {
      return const LinkRejected(UploadFailed(UploadFailureKind.invalidInput));
    }
    try {
      final node = await _run(
        () => _files.createFile(
          parent: request.parent,
          name: request.name,
          blob: request.blob,
          mediaType: request.mediaType,
          onConflict: request.onConflict.wire,
          idempotencyKey: idempotencyKey,
        ),
      );
      if (node.parent != request.parent ||
          (node.blake3 != null && node.blake3 != request.blob)) {
        return const LinkRejected(
          UploadFailed(UploadFailureKind.contractViolation),
        );
      }
      return LinkCreated(node.id);
    } on RemoteFailure catch (failure) {
      return LinkRejected(
        UploadFailed(switch (failure.kind) {
          RemoteFailureKind.cancelled => UploadFailureKind.cancelled,
          RemoteFailureKind.stale => UploadFailureKind.sessionUnavailable,
          _ => UploadFailureKind.network,
        }),
      );
    } on StubeProblem catch (problem) {
      final answer = _answerOf(problem);
      if (answer is LinkConflict) _askedIn[answer.existing] = request.parent;
      return answer;
    } on FilesAnswerMalformed {
      return const LinkRejected(
        UploadFailed(UploadFailureKind.contractViolation),
      );
    } on FormatException {
      // A 2xx that is not JSON: the create may have been carried out.
      return const LinkRejected(
        UploadFailed(UploadFailureKind.contractViolation),
      );
    } on Object {
      return const LinkRejected(UploadFailed(UploadFailureKind.network));
    }
  }

  static LinkResponse _answerOf(StubeProblem problem) {
    final existing = problem.extensions['existing'];
    if (problem.status == 409 &&
        problem.type == _nameConflict &&
        existing is String &&
        _nodeId.hasMatch(existing)) {
      return LinkConflict(existing);
    }
    final scope = problem.extensions['scope'];
    return LinkRejected(
      UploadServerFailure(
        status: problem.status,
        problemType: problem.type,
        retryAfter: problem.retryAfter,
        scope: problem.status == 507 && scope is String ? scope : null,
      ),
    );
  }

  @override
  Future<LinkedNode?> node(String id) async {
    if (!_nodeId.hasMatch(id)) {
      throw const RemoteFailure(kind: RemoteFailureKind.invalidInput);
    }
    try {
      final node = await _run(() => _files.getNode(id));
      // The node that held a name is the item's only while it still sits in the
      // folder the create asked for. One moved out since, or whose parent the
      // answer does not say, is not the node the 409 meant. A wait would
      // only replay the stored 409 (same key), so the person is asked.
      final asked = _askedIn[id];
      if (asked != null && node.parent != asked) {
        throw const RemoteAccessDenied();
      }
      return _nodeOf(node);
    } on StubeProblem catch (problem) {
      if (problem.status == 404 && problem.type == _notFound) return null;
      throw _readFailure(problem);
    } on Object catch (error) {
      throw _readFailure(error);
    }
  }

  @override
  Future<ChildrenPage> children(String folderId, {String? cursor}) async {
    if (!_folderId.hasMatch(folderId)) {
      throw const RemoteFailure(kind: RemoteFailureKind.invalidInput);
    }
    try {
      final page = await _run(
        () => _files.listChildren(folderId, cursor: cursor, limit: _pageLimit),
      );
      // A cursor that leads back to itself never ends: the listing is not whole.
      if (page.nextCursor != null && page.nextCursor == cursor) {
        return const ChildrenPage([], truncated: true);
      }
      return ChildrenPage([
        for (final item in page.items) _nodeOf(item),
      ], next: page.nextCursor);
    } on FilesAnswerMalformed {
      return const ChildrenPage([], truncated: true);
    } on Object catch (error) {
      throw _readFailure(error);
    }
  }

  static LinkedNode _nodeOf(FilesNode node) {
    final hash = node.blake3;
    return LinkedNode(
      id: node.id,
      name: node.name,
      isFolder: node.kind == 'folder',
      blake3: hash != null && _hash.hasMatch(hash) ? hash : null,
    );
  }

  static Object _readFailure(Object error) {
    if (error is RemoteFailure || error is RemoteAccessDenied) return error;
    if (error is StubeProblem) {
      return switch (error.status) {
        403 => const RemoteAccessDenied(),
        401 => const RemoteFailure(kind: RemoteFailureKind.unauthenticated),
        429 => RemoteFailure(
          kind: RemoteFailureKind.rateLimited,
          retryAfter: error.retryAfter,
        ),
        _ => const RemoteFailure(),
      };
    }
    return const RemoteFailure();
  }
}
