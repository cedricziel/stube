import 'dart:async';
import 'dart:collection';
import 'dart:math';

import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';

import 'account_session_auth_handler.dart';
import 'account_sessions.dart';
import 'in_language.dart';
import 'photos_bucket_etag.dart';

/// Opens a backing file only if [current] still holds after checking access.
/// Returns false when the host cannot show the file.
typedef SourceFileOpener = Future<bool> Function(
  String id,
  bool Function() current,
);

/// Display fields from an authorized still. No file paths or coordinates.
typedef LibraryPhotoInfo = ({
  String name,
  String? sourceFile,
  String takenLocal,

  /// Whether no capture date is known: only the day of [takenLocal] says something then, the
  /// one the file was added or last changed on.
  bool noCaptureDate,

  /// Whether the date was read from the file's name.
  bool fromFileName,
  int bytes,
  String? dimensions,
  String camera,
  String place,
});

/// One named creation attempt. Keep this instance across lost responses.
final class AlbumCreation {
  /// Starts an independent creation, even if another album has this title.
  AlbumCreation(this.title, {this.description});

  /// The exact title sent with every attempt.
  final String title;

  /// The optional description bound to this creation key.
  final String? description;

  final String _key = _newKey();

  static String _newKey() {
    final random = Random.secure();
    return List.generate(
      16,
      (_) => random.nextInt(256).toRadixString(16).padLeft(2, '0'),
    ).join();
  }
}

/// Outcome for the single photo submitted to an album.
enum AlbumAddResult {
  /// The server added this photo.
  added,

  /// The photo already belonged to this album.
  alreadyPresent,

  /// The server refused or could not find this photo.
  unavailable,
}

/// A thumbnail transport was withheld by its owner's active retry deadline.
final class OwnerAlbumThumbnailRequestDeferred implements Exception {
  /// Creates the retry-deadline signal.
  const OwnerAlbumThumbnailRequestDeferred();
}

/// Lets a caller cancel one thumbnail call and learn when its HTTP work is gone.
///
/// A cancelled call treats itself as stale: it sends nothing further (a 401
/// replay included), refreshes no token and reports no reauthentication, and
/// fails with a [StateError]. An in-flight request is aborted, before or after
/// its headers, on transports that honour `abortTrigger`.
final class ThumbnailTransfer {
  /// Creates a handle for one thumbnail call.
  ThumbnailTransfer();

  final _abort = Completer<void>();
  final _released = Completer<void>();
  final _bodies = <void Function()>{};
  var _open = 0;
  var _settled = false;

  /// Blocks any further send for this call, aborts an in-flight request and
  /// cancels every response body of this call at its source, so a transport
  /// that ignores the abort or a paused reader cannot hold the call open. A
  /// reader still listening gets a [StateError] promptly.
  void cancel() {
    if (_abort.isCompleted) return;
    _abort.complete();
    for (final cancelBody in _bodies.toList()) {
      cancelBody();
    }
  }

  /// The file name the server gave the body, from the encoded `filename*` of its
  /// `Content-Disposition` (RFC 6266); null when it gave none that can be read. It is the
  /// server's text: a caller that names a file with it cleans it first.
  String? get fileName => _fileName;
  String? _fileName;

  static final _encodedName = RegExp(
    r"filename\*=UTF-8''([^;\s]+)",
    caseSensitive: false,
  );

  void _readFileName(http.StreamedResponse response) {
    if (response.statusCode != 200) return;
    final header = response.headers['content-disposition'] ?? '';
    final encoded = _encodedName.firstMatch(header)?.group(1);
    if (encoded == null) return;
    try {
      _fileName = Uri.decodeComponent(encoded);
    } on Object {
      // A name that is not valid percent-encoded UTF-8 is no name.
    }
  }

  /// Whether [cancel] was called.
  bool get isCancelled => _abort.isCompleted;

  /// Completes when [cancel] is called, so a reader waiting on a stalled body can stop
  /// waiting at once. Never errors.
  Future<void> get cancelled => _abort.future;

  /// Completes once the call has settled and no HTTP request or response of
  /// this call is open at the transport: never sent, send failed or aborted,
  /// or the body done, errored, or cancelled at its source. Never errors.
  Future<void> get released => _released.future;

  Future<void> get _abortTrigger => _abort.future;

  /// Completes [released] for a call answered without the network, from a saved copy.
  void settleWithoutRequest() => _settle();

  void _settle() {
    _settled = true;
    _checkReleased();
  }

  void _checkReleased() {
    if (_settled && _open == 0 && !_released.isCompleted) {
      _released.complete();
    }
  }

  void _sendFinished() {
    _open--;
    _checkReleased();
  }

  /// Follows [source] until it is done, errored or cancelled at its source.
  _TrackedBody _track(Stream<List<int>> source) {
    final controller = StreamController<List<int>>(sync: true);
    late final StreamSubscription<List<int>> subscription;
    Future<void>? stopping;
    var settled = false;
    late final void Function() cancelBody;
    void settle() {
      if (settled) return;
      settled = true;
      _bodies.remove(cancelBody);
      _sendFinished();
    }

    Future<void> stopSource() => stopping ??= subscription
        .cancel()
        .catchError((Object _) {})
        .whenComplete(settle);

    cancelBody = () {
      final listening = controller.hasListener;
      unawaited(stopSource());
      if (controller.isClosed) return;
      if (listening) {
        controller.addError(StateError('thumbnail call was cancelled'));
      }
      unawaited(controller.close());
    };
    _bodies.add(cancelBody);
    var failed = false;
    // The error handler, not Dart's `cancelOnError`, owns cancelling the
    // source, so a failing cleanup is caught by [stopSource] rather than
    // escaping as an uncaught async error.
    subscription = source.listen(
      (bytes) {
        if (failed || stopping != null) return;
        controller.add(bytes);
      },
      onError: (Object error, StackTrace stackTrace) {
        if (failed || stopping != null) return;
        failed = true;
        controller.addError(error, stackTrace);
        unawaited(stopSource());
        unawaited(controller.close());
      },
      onDone: () {
        if (failed || stopping != null) return;
        settle();
        unawaited(controller.close());
      },
      cancelOnError: false,
    )..pause();
    controller
      ..onListen = subscription.resume
      ..onPause = subscription.pause
      ..onResume = subscription.resume
      // The cleanup is observed by `released`; a listener must never wait
      // for it, so its cancel returns at once.
      ..onCancel = () {
        unawaited(stopSource());
      };
    if (isCancelled) cancelBody();
    return _TrackedBody(controller.stream, stopSource);
  }
}

class _TrackedBody {
  const _TrackedBody(this.stream, this.stop);

  final Stream<List<int>> stream;
  final Future<void> Function() stop;
}

/// Authenticated, account-bound access to an owner's album.
///
/// Each call reads one page. Opening or refreshing an album passes no cursor;
/// callers use the returned cursor only to request subsequent pages.
class OwnerAlbumContentsClient {
  /// Creates a client bound to one exact account session.
  const OwnerAlbumContentsClient({
    required this.session,
    required this.httpClient,
    required this.isCurrent,
    required this.onAuthenticationFailure,
    this.endSessionOnAuthenticationFailure = true,
    this.onReauthenticationRequired,
  });

  /// The account and server whose album contents can be read.
  final AccountSession session;

  /// Shared HTTP transport.
  final http.Client httpClient;

  /// Whether this exact session is still active in its app.
  final bool Function() isCurrent;

  /// Account-scoped session end after a refresh and replay both fail.
  final Future<void> Function(AccountSession session) onAuthenticationFailure;

  /// Reports a Library-scoped reauthentication state without ending the session.
  final Future<void> Function(AccountSession session)?
  onReauthenticationRequired;

  /// Whether a confirmed authentication failure ends this account session.
  /// Library reads disable this and return the 401 to their scoped caller.
  final bool endSessionOnAuthenticationFailure;

  /// Opens a fresh ZIP for the visible album, or null when nothing can be saved.
  /// The short-lived address stays within this call. [onPlan] gets an estimate,
  /// since the server checks access again when reading each original.
  Future<Stream<List<int>>?> albumArchive(
    String albumId, {
    required ThumbnailTransfer transfer,
    void Function(int items, int bytes)? onPlan,
  }) => _archive(
    () => PhotosDownloadRequest(
      album: "stube:photos:album:${_localId(albumId, 'album')}",
    ),
    transfer,
    onPlan,
  );

  /// Plans exactly the selected originals. A smaller plan means access changed.
  Future<Stream<List<int>>?> selectionArchive(
    List<String> assetIds, {
    required ThumbnailTransfer transfer,
    void Function(int items, int bytes)? onPlan,
  }) => _archive(
    () {
      if (assetIds.length < 2 || assetIds.length > 500) {
        throw ArgumentError('Select 2 to 500 items');
      }
      final assets = [
        for (final id in assetIds)
          "stube:photos:asset:${_localId(id, 'asset').toLowerCase()}",
      ];
      if (assets.toSet().length != assets.length) {
        throw ArgumentError('Duplicate selection');
      }
      return PhotosDownloadRequest(assets: assets);
    },
    transfer,
    onPlan,
  );

  Future<Stream<List<int>>?> _archive(
    PhotosDownloadRequest Function() request,
    ThumbnailTransfer transfer,
    void Function(int items, int bytes)? onPlan,
  ) async {
    bool fresh() => !transfer.isCancelled;
    try {
      final body = request();
      await _prepareReadForPolicy(isFresh: fresh);
      final transport = _OwnerAlbumThumbnailSendGuard(
        httpClient,
        isCurrent: isCurrent,
        isFresh: fresh,
        canSendRequest: fresh,
        transfer: transfer,
        archive: true,
      );
      final api = PhotosApi(_client(transport: transport, isFresh: fresh));
      final plan = await api.createDownload(body: body);
      _checkCurrent(isFresh: fresh);
      if (body.assets != null && plan.items != body.assets!.length) {
        throw StateError('Selection no longer available');
      }
      if (plan.items == 0) return null;
      final match = RegExp(r'^/api/photos/v1/downloads/([A-Za-z0-9_-]{43})$')
          .firstMatch(plan.download);
      if (match == null || plan.items < 0 || plan.bytes < 0) {
        throw const FormatException('Invalid album download');
      }
      onPlan?.call(plan.items, plan.bytes);
      _checkCurrent(isFresh: fresh);
      final stream = await api.openDownload(token: match[1]!);
      if (!isCurrent() || !fresh()) {
        unawaited(_cancelStream(stream));
        throw StateError('Album download ended');
      }
      return _guardStream(stream, isFresh: fresh);
    } finally {
      transfer._settle();
    }
  }

  /// The latest ledger observation from each phone in this account and household.
  Future<List<PhotosPhoneBackup>> listPhoneBackups() async {
    await _prepareRequest();
    final api = PhotosApi(_client(transport: _guardedTransport(isCurrent)));
    final page = await api.listPhoneBackups();
    _checkCurrent();
    return page.reports;
  }

  /// Publishes counts only in the household that owns the upload ledger.
  Future<void> reportPhoneBackup(
    String household,
    PhotosPhoneBackup report,
  ) async {
    await _prepareRequest();
    final api = PhotosApi(_client(transport: _guardedTransport(isCurrent)));
    await api.reportPhoneBackup(
      body: PhotosReportPhoneBackup(household: household, report: report),
    );
    _checkCurrent();
  }

  /// Reads the photo or video a link names, as a Library item without its thumbnail version.
  Future<PhotosTimelineBucketItem> linkedPhoto(String assetId) async {
    final id = _localId(assetId, 'asset');
    await _prepareRequest();
    final api = PhotosApi(_client(transport: _guardedTransport(isCurrent)));
    final asset = await api.getAsset(id: id);
    _checkCurrent();
    if (asset.id != 'stube:photos:asset:$id') {
      throw const FormatException('Unexpected photo');
    }
    if (asset.accountState.hidden) {
      throw const StubeProblem(
        type: 'urn:stube:problem:not-found',
        title: 'Not found',
        status: 404,
      );
    }
    return PhotosTimelineBucketItem(
      archived: asset.accountState.archived,
      favourite: asset.accountState.favourite,
      hasMotion: asset.hasMotion,
      id: asset.id,
      kind: asset.kind,
      noCaptureDate: asset.sources.taken == 'file-time' ? true : null,
      takenLocal: asset.takenLocal,
      thumbV: '',
    );
  }

  /// Where a player streams the video, or with [motion] a photo's paired clip, after the server
  /// confirmed this account can see it.
  ///
  /// The headers carry the account's access token: hand them to a player for this URL only, and
  /// never log them.
  Future<({Uri url, Map<String, String> headers})> videoSource(
    String assetId, {
    bool motion = false,
  }) async {
    final item = await linkedPhoto(assetId);
    if (motion && !item.hasMotion) {
      throw const StubeProblem(
        type: 'urn:stube:problem:not-found',
        title: 'Not found',
        status: 404,
      );
    }
    if (!motion && item.kind != 'video') {
      throw const FormatException('Expected a video');
    }
    final token = await _prepareRequest();
    return (
      url: session.server.origin.replace(
        path:
            '/api/photos/v1/assets/${_localId(assetId, 'asset')}/${motion ? 'motion' : 'original'}',
      ),
      headers: {'Authorization': 'Bearer $token'},
    );
  }

  /// Asks for what [videoSource] named and throws the server's refusal, which a player that
  /// failed doesn't tell. The answer's body is not read.
  Future<void> checkVideo(String assetId, {bool motion = false}) async {
    final body = await _openStream(
      assetId: assetId,
      open: (api, id) =>
          motion ? api.getAssetMotion(id: id) : api.getAssetOriginal(id: id),
      canSendRequest: null,
      isFresh: null,
    );
    unawaited(_cancelStream(body));
  }

  /// Reads metadata for the exact Library still without requesting hidden items.
  ///
  /// The server names the place in [language], a tag such as `de`, unless the account chose one.
  Future<LibraryPhotoInfo> photoInfo(String assetId, {String? language}) async {
    final id = _localId(assetId, 'asset');
    await _prepareRequest();
    final transport = _guardedTransport(isCurrent);
    final api = PhotosApi(
      _client(
        transport: language == null
            ? transport
            : InLanguage(transport, () => language),
      ),
    );
    final asset = await api.getAsset(id: id);
    _checkCurrent();
    if (asset.id != 'stube:photos:asset:$id' ||
        asset.kind != 'photo' ||
        asset.accountState.hidden) {
      throw const FormatException('Unexpected photo');
    }
    String join(List<String?> parts, String separator) => parts
        .whereType<String>()
        .map((part) => part.trim())
        .where((part) => part.isNotEmpty)
        .toSet()
        .join(separator);
    final place = asset.place;
    return (
      sourceFile: asset.source?.file,
      name: asset.fileName,
      takenLocal: asset.takenLocal,
      noCaptureDate: asset.sources.taken == 'file-time',
      fromFileName: asset.sources.taken == 'file-name',
      bytes: asset.size,
      dimensions: asset.width != null && asset.height != null
          ? '${asset.width} × ${asset.height}'
          : null,
      camera: join([asset.camera.make, asset.camera.model], ' '),
      // The country by its name, the code when the server sent none.
      place: join([
        place?.city,
        place?.region,
        place?.countryName ?? place?.country,
      ], ', '),
    );
  }

  /// Reads the name, description, photo order and revision together before the owner edits an album.
  Future<({String title, String description, String sort, int revision})>
  albumDetails(String albumId) async {
    final album = await this.album(albumId);
    if (album.role != 'owner') throw StateError('Expected an owned album');
    return (
      title: album.title,
      description: album.description,
      sort: album.sort,
      revision: album.revision,
    );
  }

  /// Reads the current account's suggestion without requesting any originals.
  Future<({String album, DateTime expiresAt})> albumSuggestion() async {
    await _prepareRequest();
    final api = PhotosApi(_client(transport: _guardedTransport(isCurrent)));
    final suggestion = await api.getAlbumSuggestion();
    _checkCurrent();
    final id = _localId(suggestion.album, 'album');
    if (suggestion.album != 'stube:photos:album:$id') {
      throw StateError('Expected a global Photos album ID');
    }
    return (album: suggestion.album, expiresAt: suggestion.expiresAt);
  }

  /// Opens a destination by ID. The list reloads its count on return.
  Future<PhotosAlbumSummary> albumForOpening(String id) async =>
      openingSummary(await album(id));

  /// What the list would say of [detail], for an album opened without it.
  static PhotosAlbumSummary openingSummary(PhotosAlbum detail) {
    return PhotosAlbumSummary(
      id: detail.id,
      title: detail.title,
      description: detail.description,
      role: detail.role,
      count: 0,
      shared: detail.role != 'owner',
      updatedAt: detail.updatedAt,
      owner: detail.owner,
    );
  }

  /// Records that the person saw the album as it was at [through], the time
  /// its detail was read.
  Future<void> markAlbumSeen(String albumId, DateTime through) async {
    final id = _localId(albumId, 'album');
    await _prepareRequest();
    final api = PhotosApi(_client(transport: _guardedTransport(isCurrent)));
    await api.markAlbumSeen(
      id: id,
      body: PhotosAlbumSeen(through: through),
    );
    _checkCurrent();
  }

  /// Reads one album the account owns or that is shared with it.
  Future<PhotosAlbum> album(String albumId) async {
    final id = _localId(albumId, 'album');
    await _prepareRequest();
    final api = PhotosApi(_client(transport: _guardedTransport(isCurrent)));
    final album = await api.getAlbum(id: id);
    _checkCurrent();
    if (album.id != 'stube:photos:album:$id') {
      throw StateError('Expected the requested album');
    }
    return album;
  }

  /// Creates an owned album and returns the verified global ID for adding photos.
  Future<String> createAlbum(AlbumCreation creation) async {
    await _prepareRequest();
    // The generated createAlbum method doesn't expose a caller-supplied key.
    final album = await _client(transport: _guardedTransport(isCurrent))
        .post<PhotosAlbum>(
          '/api/photos/v1/albums',
          body: PhotosNewAlbum(
            title: creation.title,
            description: creation.description,
          ).toJson(),
          idempotencyKey: creation._key,
          decode: (json) => PhotosAlbum.fromJson(json as Map<String, dynamic>),
        );
    _checkCurrent();
    final id = _localId(album.id, 'album');
    if (album.id != 'stube:photos:album:$id' ||
        album.role != 'owner' ||
        album.title != creation.title ||
        album.description != (creation.description ?? '')) {
      throw const FormatException('Unexpected created album');
    }
    return album.id;
  }

  /// Adds one existing photo and checks its individual result before confirming.
  Future<AlbumAddResult> addPhotoToAlbum(String albumId, String assetId) async {
    return (await addPhotosToAlbum(albumId, [assetId])).single;
  }

  /// Matches every requested photo to exactly one server outcome.
  Future<List<AlbumAddResult>> addPhotosToAlbum(
    String albumId,
    List<String> assetIds,
  ) async {
    final id = _localId(albumId, 'album');
    final assets = [
      for (final asset in assetIds)
        'stube:photos:asset:${_localId(asset, 'asset')}',
    ];
    if (assets.isEmpty ||
        assets.length > 500 ||
        assets.toSet().length != assets.length) {
      throw const FormatException('Expected 1 to 500 distinct photos');
    }
    await _prepareRequest();
    final api = PhotosApi(_client(transport: _guardedTransport(isCurrent)));
    final result = await api.addAlbumAssets(
      id: id,
      body: PhotosAddAssets(assets: assets),
    );
    _checkCurrent();
    final outcomes = {
      for (final asset in result.added) asset: AlbumAddResult.added,
      for (final skip in result.skipped)
        skip.id: switch (skip.reason) {
          PhotosSkipReason.alreadyPresent => AlbumAddResult.alreadyPresent,
          PhotosSkipReason.forbidden ||
          PhotosSkipReason.notFound => AlbumAddResult.unavailable,
        },
    };
    if (result.added.length + result.skipped.length != assets.length ||
        !assets.every(outcomes.containsKey)) {
      throw const FormatException('Unexpected album membership response');
    }
    return [for (final asset in assets) outcomes[asset]!];
  }

  /// Removes only membership. False means the server skipped this asset.
  Future<bool> removePhotoFromAlbum(String albumId, String assetId) async =>
      (await removePhotosFromAlbum(albumId, [assetId])).isEmpty;

  /// Removes only memberships, in one request, and answers which of [assetIds] the server
  /// skipped.
  Future<Set<String>> removePhotosFromAlbum(
    String albumId,
    List<String> assetIds,
  ) async {
    final id = _localId(albumId, 'album');
    final assets = [
      for (final asset in assetIds)
        'stube:photos:asset:${_localId(asset, 'asset')}',
    ];
    if (assets.isEmpty ||
        assets.length > 500 ||
        assets.toSet().length != assets.length) {
      throw const FormatException('Expected 1 to 500 distinct photos');
    }
    await _prepareRequest();
    final api = PhotosApi(_client(transport: _guardedTransport(isCurrent)));
    final result = await api.removeAlbumAssets(
      id: id,
      body: PhotosRemoveAssets(assets: assets),
    );
    _checkCurrent();
    final skipped = {for (final skip in result.skipped) skip.id};
    final answered = {...result.removed, ...skipped};
    if (result.removed.length + result.skipped.length != assets.length ||
        !assets.every(answered.contains)) {
      throw const FormatException('Unexpected album removal response');
    }
    return {
      for (final (index, asset) in assets.indexed)
        if (skipped.contains(asset)) assetIds[index],
    };
  }

  /// Changes the supplied album fields, conditional on the revision the owner saw.
  Future<void> updateAlbumDetails(
    String albumId,
    int revision, {
    String? title,
    String? description,
    String? sort,
  }) async {
    final id = _localId(albumId, 'album');
    await _prepareRequest();
    final api = PhotosApi(_client(transport: _guardedTransport(isCurrent)));
    await api.updateAlbum(
      id: id,
      ifMatch: '"$revision"',
      body: PhotosUpdateAlbum(
        title: title,
        description: description,
        sort: sort,
      ),
    );
    _checkCurrent();
  }

  /// Chooses the photo [assetId] as the cover of an owned album, or with null returns the album
  /// to its newest photo, conditional on the revision the owner saw.
  Future<PhotosAlbum> setAlbumCover(
    String albumId,
    int revision,
    String? assetId,
  ) async {
    final id = _localId(albumId, 'album');
    await _prepareRequest();
    final api = PhotosApi(_client(transport: _guardedTransport(isCurrent)));
    final album = await api.updateAlbum(
      id: id,
      ifMatch: '"$revision"',
      body: PhotosUpdateAlbum(
        cover: assetId == null
            ? const Patch<String>.clear()
            : Patch<String>.set(assetId),
      ),
    );
    _checkCurrent();
    return album;
  }

  /// Deletes an owned album. Its photos stay in the library.
  Future<void> deleteAlbum(String albumId) async {
    final id = _localId(albumId, 'album');
    await _prepareRequest();
    await PhotosApi(_client(transport: _guardedTransport(isCurrent)))
        .deleteAlbum(id: id);
    _checkCurrent();
  }

  /// Reads one page of owner-only assets for [albumId].
  ///
  /// A null [cursor] always makes a fresh first-page request. The API does not
  /// currently support conditional page validators. [newSince], from an earlier
  /// first page's totals, keeps what is new counted from the same look.
  Future<PhotosAlbumAssetPage> listAlbumAssets({
    required String albumId,
    String? cursor,
    int? limit,
    String? newSince,
  }) async {
    final localId = _localId(albumId, 'album');
    await _prepareRequest();
    final api = PhotosApi(_client());
    final page = await api.listAlbumAssets(
      id: localId,
      cursor: cursor,
      limit: limit,
      newSince: newSince,
    );
    _checkCurrent();
    return page;
  }

  /// Reads the server's current online timeline bucket index.
  ///
  /// With [person], only the photos that show that person. With [area], as
  /// [PhotosMapCluster.area] gives it, only those taken there.
  Future<PhotosTimelineBucketList> listTimelineBuckets({
    String? view,
    String? kind,
    String? person,
    String? area,
    bool Function()? isFresh,
  }) async {
    await _prepareReadForPolicy(isFresh: isFresh);
    try {
      final result = await PhotosApi(
        _client(isFresh: isFresh, transport: _guardedTransport(isFresh)),
      ).listTimelineBuckets(view: view, kind: kind, person: person, bbox: area);
      _checkCurrent(isFresh: isFresh);
      return result;
    } on Object {
      _checkCurrent(isFresh: isFresh);
      rethrow;
    }
  }

  /// Reads one complete online timeline bucket, as [listTimelineBuckets] with the same filters
  /// counted it.
  Future<PhotosTimelineBucketContents> getTimelineBucket({
    required String key,
    String? view,
    String? kind,
    String? person,
    String? area,
    bool Function()? isFresh,
  }) async {
    await _prepareReadForPolicy(isFresh: isFresh);
    try {
      final transport = _EtagTransport(_guardedTransport(isFresh));
      final result =
          await PhotosApi(_client(isFresh: isFresh, transport: transport))
              .getTimelineBucket(
                key: key,
                view: view,
                kind: kind,
                person: person,
                bbox: area,
              );
      _checkCurrent(isFresh: isFresh);
      tagPhotosTimelineBucket(result, transport.etag);
      return result;
    } on Object {
      _checkCurrent(isFresh: isFresh);
      rethrow;
    }
  }

  /// Opens the authenticated thumbnail stream for an owner album asset.
  ///
  /// The stream is checked as it is consumed, so switching sessions while the
  /// response is in flight prevents old-account bytes from reaching the UI.
  /// [canSendRequest] is checked immediately before each underlying transport
  /// send, including a replay after authentication refresh. A false result
  /// throws [OwnerAlbumThumbnailRequestDeferred] without sending the request.
  ///
  /// With a [transfer], the call can be cancelled and reports when none of its
  /// HTTP work remains open; see [ThumbnailTransfer]. Without one, requests
  /// are sent exactly as before.
  Future<Stream<List<int>>> getAssetThumbnail({
    required String assetId,
    required String variant,
    String? version,
    bool Function()? canSendRequest,
    bool Function()? isFresh,
    ThumbnailTransfer? transfer,
  }) => _openAssetStream(
    assetId: assetId,
    open: (api, id) =>
        api.getAssetThumbnail(id: id, variant: variant, v: version),
    canSendRequest: canSendRequest,
    isFresh: isFresh,
    transfer: transfer,
  );

  /// Opens the picture of the face [faceId], as [getAssetThumbnail] does for a photo.
  Future<Stream<List<int>>> getFaceThumbnail({
    required String faceId,
    bool Function()? canSendRequest,
    bool Function()? isFresh,
    ThumbnailTransfer? transfer,
  }) => _openAssetStream(
    assetId: faceId,
    kind: 'face',
    open: (api, id) => api.getFaceThumbnail(id: id, size: 320),
    canSendRequest: canSendRequest,
    isFresh: isFresh,
    transfer: transfer,
  );

  /// Opens the authenticated stream of an owner asset's original file, byte
  /// for byte as the server stores it (metadata included).
  ///
  /// The whole file is requested once, with no range and never a smaller
  /// rendition in its place; a failure is the caller's to report. Staleness,
  /// cancellation and the send guards behave as for [getAssetThumbnail].
  Future<Stream<List<int>>> getAssetOriginal({
    required String assetId,
    bool Function()? canSendRequest,
    bool Function()? isFresh,
    ThumbnailTransfer? transfer,
  }) => _openAssetStream(
    assetId: assetId,
    open: (api, id) => api.getAssetOriginal(id: id),
    canSendRequest: canSendRequest,
    isFresh: isFresh,
    transfer: transfer,
  );

  /// Opens the authenticated stream of a photo's paired motion clip, whole and byte for byte as
  /// the server stores it. Staleness, cancellation and the send guards behave as for
  /// [getAssetOriginal]; a photo without a clip the account may see is a not-found problem.
  Future<Stream<List<int>>> getAssetMotion({
    required String assetId,
    bool Function()? canSendRequest,
    bool Function()? isFresh,
    ThumbnailTransfer? transfer,
  }) => _openAssetStream(
    assetId: assetId,
    open: (api, id) => api.getAssetMotion(id: id),
    canSendRequest: canSendRequest,
    isFresh: isFresh,
    transfer: transfer,
  );

  Future<Stream<List<int>>> _openAssetStream({
    required String assetId,
    required Future<Stream<List<int>>> Function(PhotosApi api, String id) open,
    required bool Function()? canSendRequest,
    required bool Function()? isFresh,
    required ThumbnailTransfer? transfer,
    String kind = 'asset',
  }) async {
    if (transfer == null) {
      return _openStream(
        assetId: assetId,
        kind: kind,
        open: open,
        canSendRequest: canSendRequest,
        isFresh: isFresh,
      );
    }
    try {
      return await _openStream(
        assetId: assetId,
        kind: kind,
        open: open,
        canSendRequest: canSendRequest,
        isFresh: () => !transfer.isCancelled && (isFresh?.call() ?? true),
        transfer: transfer,
      );
    } finally {
      transfer._settle();
    }
  }

  Future<Stream<List<int>>> _openStream({
    required String assetId,
    required Future<Stream<List<int>>> Function(PhotosApi api, String id) open,
    required bool Function()? canSendRequest,
    required bool Function()? isFresh,
    ThumbnailTransfer? transfer,
    String kind = 'asset',
  }) async {
    final localId = _localId(assetId, kind);
    await _prepareReadForPolicy(isFresh: isFresh);
    final Stream<List<int>> stream;
    try {
      final requestTransport = _guardedTransport(
        isFresh,
        canSendRequest: canSendRequest,
        transfer: transfer,
      );
      stream = await open(
        PhotosApi(_client(transport: requestTransport, isFresh: isFresh)),
        localId,
      );
    } on Object {
      if (!endSessionOnAuthenticationFailure ||
          (transfer?.isCancelled ?? false)) {
        _checkCurrent(isFresh: isFresh);
      }
      rethrow;
    }
    if (!isCurrent()) {
      unawaited(_cancelStream(stream));
      throw StateError('account session is no longer active');
    }
    if (isFresh != null && !isFresh()) {
      unawaited(_cancelStream(stream));
      throw StateError('request refresh generation is no longer current');
    }
    return _guardStream(stream, isFresh: isFresh);
  }

  StubeClient _client({http.Client? transport, bool Function()? isFresh}) =>
      StubeClient(
        baseUrl: session.server.origin,
        httpClient: transport ?? httpClient,
        auth: AccountSessionAuthHandler(
          session,
          isCurrent: isCurrent,
          isFresh: isFresh,
          onAuthenticationFailure: _handleAuthenticationFailure,
        ),
      );

  http.Client _guardedTransport(
    bool Function()? isFresh, {
    bool Function()? canSendRequest,
    ThumbnailTransfer? transfer,
  }) => isFresh == null && canSendRequest == null
      ? httpClient
      : _OwnerAlbumThumbnailSendGuard(
          httpClient,
          isCurrent: isCurrent,
          isFresh: isFresh ?? () => true,
          canSendRequest: canSendRequest ?? () => true,
          transfer: transfer,
        );

  Future<void> _handleAuthenticationFailure(AccountSession activeSession) {
    if (endSessionOnAuthenticationFailure) {
      return onAuthenticationFailure(activeSession);
    }
    return onReauthenticationRequired?.call(activeSession) ??
        Future<void>.value();
  }

  Future<void> _prepareReadForPolicy({bool Function()? isFresh}) async {
    if (endSessionOnAuthenticationFailure) {
      await _prepareRequest(isFresh: isFresh);
      return;
    }
    try {
      await _prepareRequest(isFresh: isFresh);
    } on Object {
      _checkCurrent(isFresh: isFresh);
      rethrow;
    }
  }

  /// Checks the session and returns its access token.
  Future<String> _prepareRequest({bool Function()? isFresh}) async {
    _checkCurrent(isFresh: isFresh);
    final String? token;
    try {
      token = await session.tokens.accessTokenFor();
    } on Object {
      _checkCurrent(isFresh: isFresh);
      if (session.tokens.serverConfirmedRevocation) {
        await _handleAuthenticationFailure(session);
        throw const StubeProblem(
          type: 'urn:stube:problem:unauthenticated',
          title: 'Sign in required',
          status: 401,
        );
      }
      throw sessionRefreshUnavailable;
    }
    if (token == null) {
      _checkCurrent(isFresh: isFresh);
      if (session.tokens.serverConfirmedRevocation) {
        await _handleAuthenticationFailure(session);
        throw const StubeProblem(
          type: 'urn:stube:problem:unauthenticated',
          title: 'Sign in required',
          status: 401,
        );
      }
      throw sessionRefreshUnavailable;
    }
    _checkCurrent(isFresh: isFresh);
    return token;
  }

  void _checkCurrent({bool Function()? isFresh}) {
    if (!isCurrent()) throw StateError('account session is no longer active');
    if (isFresh != null && !isFresh()) {
      throw StateError('request refresh generation is no longer current');
    }
  }

  Stream<List<int>> _guardStream(
    Stream<List<int>> source, {
    bool Function()? isFresh,
  }) {
    final events = Queue<(List<int>?, Object?, StackTrace?)>();
    late StreamSubscription<List<int>> sourceSubscription;
    Future<void>? cancellation;
    Future<void>? observedCancellation;
    late StreamController<List<int>> output;
    var paused = false;
    var canceled = false;
    var closed = false;
    var sourceDone = false;
    var drainScheduled = false;

    Future<void> cancelSource() {
      cancellation ??= Future<void>.sync(sourceSubscription.cancel);
      observedCancellation ??= cancellation!.then<void>(
        (_) {},
        onError: (_, _) {},
      );
      return observedCancellation!;
    }

    void failStale(Object error, StackTrace stackTrace) {
      if (canceled || closed) return;
      events.clear();
      closed = true;
      unawaited(cancelSource());
      output.addError(error, stackTrace);
      unawaited(output.close());
    }

    void drain() {
      if (paused || canceled || closed) return;
      while (events.isNotEmpty && !paused && !canceled && !closed) {
        final (bytes, error, stackTrace) = events.removeFirst();
        try {
          _checkCurrent(isFresh: isFresh);
        } on Object catch (staleError, staleStackTrace) {
          failStale(staleError, staleStackTrace);
          return;
        }
        if (error == null) {
          output.add(bytes!);
        } else {
          output.addError(error, stackTrace!);
        }
      }
      if (sourceDone && events.isEmpty && !paused && !closed && !canceled) {
        try {
          _checkCurrent(isFresh: isFresh);
        } on Object catch (error, stackTrace) {
          failStale(error, stackTrace);
          return;
        }
        closed = true;
        unawaited(output.close());
      }
    }

    void scheduleDrain() {
      if (drainScheduled || paused || canceled || closed) return;
      drainScheduled = true;
      scheduleMicrotask(() {
        drainScheduled = false;
        drain();
      });
    }

    output = StreamController<List<int>>(
      sync: true,
      onListen: () {
        sourceSubscription = source.listen(
          (bytes) {
            if (canceled || closed) return;
            events.add((bytes, null, null));
            scheduleDrain();
          },
          onError: (Object error, StackTrace stackTrace) {
            if (canceled || closed) return;
            events.add((null, error, stackTrace));
            scheduleDrain();
          },
          onDone: () {
            sourceDone = true;
            scheduleDrain();
          },
        );
      },
      onPause: () {
        paused = true;
        sourceSubscription.pause();
      },
      onResume: () {
        paused = false;
        sourceSubscription.resume();
        scheduleDrain();
      },
      onCancel: () {
        canceled = true;
        events.clear();
        unawaited(cancelSource());
      },
    );
    return output.stream;
  }

  Future<void> _cancelStream(Stream<List<int>> source) async {
    try {
      await source.listen((_) {}).cancel();
    } on Object {
      // Preserve the stale-session error while still attempting body cleanup.
    }
  }

  String _localId(String id, String kind) {
    final prefix = 'stube:photos:$kind:';
    final localId = id.startsWith(prefix) ? id.substring(prefix.length) : id;
    if (!_uuid.hasMatch(localId)) {
      throw ArgumentError.value(id, '${kind}Id', 'Expected a Photos $kind ID');
    }
    return localId;
  }

  static final _uuid = RegExp(
    r'^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$',
  );
}

class _OwnerAlbumThumbnailSendGuard extends http.BaseClient {
  _OwnerAlbumThumbnailSendGuard(
    this._delegate, {
    required this.isCurrent,
    required this.isFresh,
    required this.canSendRequest,
    this.transfer,
    this.archive = false,
  });

  final bool archive;
  final http.Client _delegate;
  final ThumbnailTransfer? transfer;
  final bool Function() isCurrent;
  final bool Function() isFresh;
  final bool Function() canSendRequest;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) {
    _checkCanSend();
    final transfer = this.transfer;
    return transfer == null
        ? _delegate.send(request)
        : _sendWith(transfer, request);
  }

  void _checkCanSend() {
    _checkCurrent();
    if (!canSendRequest()) {
      throw const OwnerAlbumThumbnailRequestDeferred();
    }
  }

  void _checkCurrent() {
    if (!isCurrent()) throw StateError('account session is no longer active');
    if (!isFresh()) {
      throw StateError('request refresh generation is no longer current');
    }
  }

  /// Sends a copy of [request] that [transfer] can abort, and follows its body.
  Future<http.StreamedResponse> _sendWith(
    ThumbnailTransfer transfer,
    http.BaseRequest request,
  ) async {
    final copy =
        http.AbortableRequest(
            request.method,
            request.url,
            abortTrigger: transfer._abortTrigger,
          )
          ..headers.addAll(request.headers)
          ..followRedirects = !archive && request.followRedirects
          ..maxRedirects = request.maxRedirects
          ..persistentConnection = request.persistentConnection
          ..bodyBytes = await request.finalize().toBytes();
    // Reading the body took a turn: the call may have gone stale since.
    _checkCanSend();
    transfer._open++;
    final http.StreamedResponse response;
    try {
      response = await _delegate.send(copy);
    } on Object {
      transfer._sendFinished();
      if (archive) {
        _checkCurrent();
        throw StateError('Album download failed');
      }
      rethrow;
    }
    transfer._readFileName(response);
    // A transport exception may include the one-use URL.
    final body = transfer._track(
      archive
          ? response.stream.handleError((Object _) {
              throw StateError('Album transfer interrupted');
            })
          : response.stream,
    );
    try {
      if (archive &&
          request.method == 'GET' &&
          response.statusCode >= 200 &&
          response.statusCode < 300 &&
          (response.statusCode != 200 ||
              response.headers['content-type']
                      ?.split(';')
                      .first
                      .trim()
                      .toLowerCase() !=
                  'application/zip')) {
        throw const FormatException('Expected an album ZIP');
      }
      // Never read an error body, or refresh and replay, for a stale call.
      _checkCurrent();
    } on Object {
      unawaited(body.stop());
      rethrow;
    }
    return http.StreamedResponse(
      body.stream,
      response.statusCode,
      contentLength: response.contentLength,
      request: response.request,
      headers: response.headers,
      isRedirect: response.isRedirect,
      persistentConnection: response.persistentConnection,
      reasonPhrase: response.reasonPhrase,
    );
  }

  @override
  void close() {}
}

/// Keeps the `ETag` of the last response, which the generated client drops.
class _EtagTransport extends http.BaseClient {
  _EtagTransport(this._inner);

  final http.Client _inner;
  String? etag;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    final response = await _inner.send(request);
    etag = response.headers['etag'];
    return response;
  }
}
