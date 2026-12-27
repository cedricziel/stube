import 'dart:async';

import 'package:http/http.dart' as http;
import 'package:stube_core/stube_core.dart'
    show
        AccountSession,
        AlbumAssetSkip,
        HouseholdMembersClient,
        OwnedAlbumsPage,
        OwnerAlbumContentsClient,
        PhotosAlbumsClient,
        PhotosAlbumsMalformed,
        RequestPastDeadline,
        SharingClient,
        StubeProblem;
import 'package:stube_core/upload.dart'
    show UploadFailed, UploadFailureKind, UploadServerFailure;

import 'album_adder.dart';
import 'album_guard.dart';
import 'landing_files_adapter.dart' show LandingGuard;
import 'remote_access.dart';

// `limit` of one page, the most the server allows.
const _pageSize = 200;

// The most pages one list reads: 50 pages are 10 000 albums. A list that is longer, or that
// does not end, is not whole.
const _pageBound = 50;

/// [AlbumAdds] and [AlbumList] over the SDK's [PhotosAlbumsClient]: the caller's albums, own
/// and shared with them (`GET /api/photos/v1/albums?filter=all`), and the add of one photo to
/// one of them
/// (`POST /api/photos/v1/albums/{id}/assets`), under the item's own key.
///
/// The wire (`stube-photos` `albums_rest.rs`, `albums.rs`, `album_items.rs`): a page is
/// `{items: [{id, title, role, shared, ...}], next_cursor: string|null}` with the global album
/// id `stube:photos:album:<uuid>`; the add takes `{"assets": [global asset ids]}` and answers
/// `{added: [...], skipped: [{id, reason}]}`, `409 photos:album-limit` or `409 conflict` (the
/// same key is still running), `400 validation`, `403`, `404`, and from the gateway `422
/// idempotency-key-reused` (the same key for another body) and `429` with `Retry-After`.
///
/// The adapter says what the server says and reads nothing into it: an unknown role is listed
/// and is not writable ([AlbumListing.writable]), `shared` is the server's bool and an entry
/// without one makes the whole list incomplete.
///
/// A list is whole or it is a [RemoteFailure]: every page is followed through `next_cursor`
/// (the key must be there), and a cursor that comes back, a list past [_pageBound] pages, an
/// album id twice or an entry that is not well formed makes it incomplete. A partial list is
/// never returned.
///
/// What `StubeClient.send` can send again inside one call: the list `GET` once after a `401`
/// (it refreshes the token and repeats the request); the add `POST` never (its body is a
/// stream, spent after the first send, so a `401` is only reported), and neither a `409` nor a
/// dropped connection is repeated. Every request, a replay after a refresh included, goes
/// through the [LandingGuard] under the transport, which looks at the run before and after it.
/// A later [add] looks at the run again.
///
/// [SdkAlbums.forSession] is the one way to build it. It is not constructed anywhere in the
/// app yet.
final class SdkAlbums implements AlbumAdds, AlbumAudiences {
  SdkAlbums._(
    this._client,
    this._contents,
    this._sharing,
    this._members,
    this._guard,
  );

  /// The adapter for one run of [session]'s account.
  ///
  /// The client goes to the session's own server with its token over [httpClient] and sends
  /// nothing once [isCurrent] says the run no longer holds: it is asked before and after every
  /// request, so it must compose the account, household, token generation, ACL epoch and policy
  /// of the run. [cancel] ends the run when it completes, with a value or an error; one request
  /// may take [timeout].
  factory SdkAlbums.forSession(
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
    final guarded = guard.wrap(httpClient);
    return SdkAlbums._(
      PhotosAlbumsClient.forSession(
        session,
        httpClient: guarded,
        isCurrent: isCurrent,
        onAuthenticationFailure: onAuthenticationFailure,
      ),
      OwnerAlbumContentsClient(
        session: session,
        httpClient: guarded,
        isCurrent: isCurrent,
        onAuthenticationFailure: onAuthenticationFailure,
      ),
      SharingClient.forSession(
        session,
        httpClient: guarded,
        isCurrent: isCurrent,
        onAuthenticationFailure: onAuthenticationFailure,
      ),
      HouseholdMembersClient(
        session: session,
        httpClient: guarded,
        isCurrent: isCurrent,
        onAuthenticationFailure: onAuthenticationFailure,
      ),
      guard,
    );
  }

  final PhotosAlbumsClient _client;
  final OwnerAlbumContentsClient _contents;
  final SharingClient _sharing;
  final HouseholdMembersClient _members;
  final LandingGuard _guard;

  // The listed albums of other people, whose shares the caller may not read.
  final _theirs = <String>{};

  // One call: the run is looked at before and after, and a fault is read only after that look,
  // so a run that is over reports why, never what the server said.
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
  Future<List<AlbumListing>> list() async {
    final albums = <AlbumListing>[];
    final ids = <String>{};
    final cursors = <String>{};
    String? cursor;
    for (var pages = 0; pages < _pageBound; pages++) {
      final page = await _read(cursor);
      for (final album in page.items) {
        if (!ids.add(album.id)) throw const RemoteFailure();
        if (album.role != 'owner') _theirs.add(album.id);
        albums.add(
          AlbumListing(
            id: album.id,
            role: album.role,
            shared: album.shared,
            name: album.title,
          ),
        );
      }
      final next = page.nextCursor;
      if (next == null) return albums;
      // A cursor that leads back to one already read never ends: the list is not whole.
      if (next == cursor || !cursors.add(next)) throw const RemoteFailure();
      cursor = next;
    }
    throw const RemoteFailure();
  }

  @override
  Future<String?> audience(String albumId) async {
    try {
      final List<String> subjects;
      final bool everyone;
      if (_theirs.contains(albumId)) {
        final audience = (await _run(() => _contents.album(albumId))).audience;
        if (audience == null) return null;
        everyone = audience.everyone;
        subjects = audience.accounts;
      } else {
        final shares = await _run(() => _sharing.shares(albumId));
        subjects = [for (final share in shares) share.subject];
        everyone = subjects.any((s) => s.startsWith('stube:core:household:'));
      }
      if (everyone) {
        return 'everyone in the household, including people who join later';
      }
      if (subjects.isEmpty) return null;
      final members = await _run(_members.listMembers);
      return _people(subjects, {for (final m in members) m.id: m.displayName});
    } on Object {
      return null;
    }
  }

  static String _people(List<String> subjects, Map<String, String> names) {
    final known = [for (final subject in subjects) ?names[subject]]..sort();
    final unknown = subjects.length - known.length;
    final all = [
      ...known,
      if (unknown == 1) known.isEmpty ? 'one person' : 'one other person',
      if (unknown > 1)
        known.isEmpty ? '$unknown people' : '$unknown other people',
    ];
    if (all.length == 1) return all.single;
    return '${all.take(all.length - 1).join(', ')} and ${all.last}';
  }

  Future<OwnedAlbumsPage> _read(String? cursor) async {
    try {
      return await _run(
        () => _client.listPage(cursor: cursor, limit: _pageSize, shared: true),
      );
    } on Object catch (error) {
      throw _readFailure(error);
    }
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
    if (error is ArgumentError) {
      return const RemoteFailure(kind: RemoteFailureKind.invalidInput);
    }
    return const RemoteFailure();
  }

  @override
  Future<AlbumAddResponse> add(
    String albumId,
    List<String> assetIds, {
    required String idempotencyKey,
    bool Function()? pastDeadline,
  }) async {
    // The caller may change its list as soon as this returns a future, and the guard
    // settles first: what is sent and checked is the list as it is now.
    final asked = List<String>.unmodifiable(assetIds);
    try {
      final done = await _run(
        () => _client.addAssets(
          albumId,
          asked,
          idempotencyKey: idempotencyKey,
          pastDeadline: pastDeadline,
        ),
      );
      return AlbumAdded(
        added: done.added,
        skipped: {
          for (final entry in done.skipped.entries)
            entry.key: switch (entry.value) {
              AlbumAssetSkip.notFound => AlbumSkip.notFound,
              AlbumAssetSkip.forbidden => AlbumSkip.forbidden,
              AlbumAssetSkip.alreadyPresent => AlbumSkip.alreadyPresent,
            },
        },
      );
    } on RemoteFailure catch (failure) {
      // Cancel and stale come first: `_run` looks at the run before it lets a fault out.
      return AlbumAddRejected(
        UploadFailed(switch (failure.kind) {
          RemoteFailureKind.cancelled => UploadFailureKind.cancelled,
          RemoteFailureKind.stale => UploadFailureKind.sessionUnavailable,
          _ => UploadFailureKind.network,
        }),
      );
    } on RequestPastDeadline {
      // Held back by the deadline at the last look: nothing was sent.
      return const AlbumAddPastDeadline();
    } on StubeProblem catch (problem) {
      return AlbumAddRejected(
        UploadServerFailure(
          status: problem.status,
          problemType: problem.type,
          retryAfter: problem.retryAfter,
        ),
      );
    } on PhotosAlbumsMalformed {
      // The answer is not a partition of what was asked: the add may have been carried
      // out, so it is never "added" and never "refused".
      return const AlbumAddRejected(
        UploadFailed(UploadFailureKind.contractViolation),
      );
    } on ArgumentError {
      return const AlbumAddRejected(
        UploadFailed(UploadFailureKind.invalidInput),
      );
    } on Object {
      return const AlbumAddRejected(UploadFailed(UploadFailureKind.network));
    }
  }
}
