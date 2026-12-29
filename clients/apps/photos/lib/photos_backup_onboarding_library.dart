import 'package:flutter/foundation.dart';

import 'backup/account_scope.dart';
import 'backup/album_cover.dart';
import 'backup/backup_access.dart';
import 'backup/backup_access_request.dart';
import 'backup/covered_library.dart';
import 'backup/library_source.dart';
import 'photos_backup_album_choice.dart';
import 'photos_backup_onboarding.dart';
import 'photos_backup_setup_form.dart';

/// A call or an answer belongs to an account that is no longer the one signed in.
final class OnboardingSessionChanged implements Exception {
  /// The fixed-code refusal.
  const OnboardingSessionChanged();

  @override
  String toString() => 'OnboardingSessionChanged';
}

/// The library cannot be counted because Photos may not read it, now or by the time the
/// count ended.
final class BackupCountUnavailable implements Exception {
  /// A count refused under [access], which is not full or limited.
  const BackupCountUnavailable(this.access);

  /// What the person allowed when the count was refused.
  final LibraryAccess access;

  @override
  String toString() => 'BackupCountUnavailable';
}

/// What Photos may read changed (all to some, or some to all) while the library was being
/// counted, so the pass may hold items that were withdrawn or miss ones that were added. No
/// number is given; asking again counts afresh.
final class BackupAccessChanged implements Exception {
  /// A count that began under [before] and ended under [after].
  const BackupAccessChanged(this.before, this.after);

  /// What the person allowed when the count began.
  final LibraryAccess before;

  /// What the person allowed when it ended.
  final LibraryAccess after;

  @override
  String toString() => 'BackupAccessChanged';
}

/// The real access, settings and count behind [PhotosBackupOnboardingPorts] (mobile-apps 17.1),
/// over the library services Photos already has: [BackupAccessFlow] for the permission and its
/// one prompt, [AppSettingsOpener] for the phone's settings, [LibrarySource] for the count.
///
/// Every call is for one account and checks it is still the signed-in one ([currentScope]) before
/// it starts and again before it answers, so nothing is asked of the phone on behalf of an account
/// that left and no answer reaches another. Reading access never prompts or scans. Only
/// [requestAccess] prompts, and the flow calls it only after the person pressed "Allow access".
/// Counting reads each asset's metadata, never its content, and a pass that is under way is
/// joined by overlapping requests instead of repeated; a pass of an account that left stops and
/// the next one starts only after it ended, so the library is never enumerated twice at once.
/// Nothing is kept between passes.
///
/// It registers nothing and starts no run: [ports] takes those from the caller.
final class PhotosBackupOnboardingLibrary {
  /// The adapters over [access], [settings] and [source]; [currentScope] is the account signed in
  /// now, or null.
  PhotosBackupOnboardingLibrary({
    required this._access,
    required this._source,
    required this._settings,
    required this._currentScope,
    this._albumCover = deviceAlbumCover,
  });

  final BackupAccessFlow _access;
  final LibrarySource _source;
  final AppSettingsOpener _settings;
  final AccountScope? Function() _currentScope;
  final Future<Uint8List?> Function(String localId) _albumCover;

  Future<void>? _opening;
  _Pass? _pass;

  /// The onboarding ports with these adapters; registration, the first run and the device name
  /// are the caller's.
  PhotosBackupOnboardingPorts ports({
    required String Function(AccountScope scope) suggestedDeviceName,
    required Future<void> Function(BackupOnboardingSubmission submission)
    registerDevice,
    required Future<void> Function(BackupOnboardingSubmission submission)
    startFirstRun,
    PhotosBackupContinuePorts? continuing,
  }) => PhotosBackupOnboardingPorts(
    continuing: continuing,
    readAccess: readAccess,
    requestAccess: requestAccess,
    showSettings: showSettings,
    countItems: countItems,
    albums: _source is LibraryAlbumSource
        ? (scope) => BackupSetupAlbums(
            list: () => listAlbums(scope),
            cover: _albumCover,
            knowsEmpty: defaultTargetPlatform != TargetPlatform.android,
            shared: defaultTargetPlatform == TargetPlatform.iOS
                ? () => listSharedAlbums(scope)
                : null,
          )
        : null,
    suggestedDeviceName: suggestedDeviceName,
    registerDevice: registerDevice,
    startFirstRun: startFirstRun,
  );

  void _requireCurrent(AccountScope scope) {
    if (_currentScope() != scope) throw const OnboardingSessionChanged();
  }

  /// The access as it is now, for [scope]. Never prompts, never scans.
  Future<BackupAccess> readAccess(AccountScope scope) async {
    _requireCurrent(scope);
    final access = await _access.current();
    _requireCurrent(scope);
    return access;
  }

  /// Raises the system's prompts for [scope] and reports what was granted. Call it only after
  /// the person confirmed the explanation.
  Future<BackupAccess> requestAccess(AccountScope scope) async {
    _requireCurrent(scope);
    final granted = await _access.requestAfterExplanation();
    _requireCurrent(scope);
    return granted;
  }

  /// Opens the phone's settings for the app; a press while it is opening joins that one.
  Future<void> showSettings() =>
      _opening ??= Future<void>.sync(_settings.open)
          .catchError((Object cause) {
            throw LibraryPlatformFailed(cause.runtimeType.toString());
          })
          .whenComplete(() => _opening = null);

  /// The iCloud Shared Albums, for [scope]: null when only selected photos may be seen, so
  /// they cannot be listed. Never prompts.
  Future<List<LibraryAlbum>?> listSharedAlbums(AccountScope scope) async {
    _requireCurrent(scope);
    final source = _source;
    if (source is! SharedAlbumSource) return const [];
    if (await source.access() == LibraryAccess.limited) return null;
    final albums = await source.sharedAlbums();
    _requireCurrent(scope);
    return albums;
  }

  /// The phone's albums, for [scope]. Never prompts.
  Future<List<LibraryAlbum>> listAlbums(AccountScope scope) async {
    _requireCurrent(scope);
    final source = _source;
    if (source is! LibraryAlbumSource) throw const LibraryAlbumsUnsupported();
    final albums = await source.albums();
    _requireCurrent(scope);
    return albums;
  }

  /// How many items a backup of [request]'s range would cover: photos, and videos when asked,
  /// taken at or after the day (by the taken date, else the modified date).
  Future<int> countItems(BackupSetupCountRequest request) async {
    final scope = request.scope;
    _requireCurrent(scope);
    final census = await _censusFor(scope);
    _requireCurrent(scope);
    final albums = request.albums;
    final shared = albums != null
        ? request.sharedAlbums
        : _source is SharedAlbumSource
        ? everySharedAlbum
        : null;
    final picked = albums == null
        ? null
        : await assetsOfAlbums(_source, albums);
    final alsoShared = shared == null
        ? null
        : await coveredLibrary(
            _source,
            since: request.since,
            albums: const {},
            sharedAlbums: shared,
          ).listing().where((a) {
            return request.includeVideos || a.kind != LibraryKind.video;
          }).length;
    _requireCurrent(scope);
    return census.count(
          since: request.since,
          videos: request.includeVideos,
          picked: picked,
        ) +
        (alsoShared ?? 0);
  }

  Future<_Census> _censusFor(AccountScope scope) {
    final running = _pass;
    if (running != null && running.scope == scope) return running.result;
    final earlier = running?.settled ?? Future<void>.value();
    final result = earlier.then((_) => _enumerate(scope));
    final pass = _Pass(
      scope,
      result,
      result.then<void>((_) {}, onError: (Object _) {}),
    );
    _pass = pass;
    pass.settled.then((_) {
      if (identical(_pass, pass)) _pass = null;
    });
    return result;
  }

  Future<_Census> _enumerate(AccountScope scope) async {
    _requireCurrent(scope);
    final before = await _readableAccess();
    _requireCurrent(scope);
    final photos = <(String, int)>[];
    final videos = <(String, int)>[];
    try {
      await for (final asset in _source.listing()) {
        // Leaving the loop cancels the stream: an account that left stops the read.
        _requireCurrent(scope);
        final when = asset.date.millisecondsSinceEpoch;
        (asset.kind == LibraryKind.video ? videos : photos).add((
          asset.localId,
          when,
        ));
      }
    } on OnboardingSessionChanged {
      rethrow;
    } on LibraryPlatformFailed {
      rethrow;
    } on Object catch (cause) {
      throw LibraryPlatformFailed(cause.runtimeType.toString());
    }
    _requireCurrent(scope);
    // Changed while it read (revoked, narrowed or widened): what came back may hold withdrawn
    // items or miss new ones, so no number is given. A new request counts afresh.
    final after = await _readableAccess();
    if (after != before) throw BackupAccessChanged(before, after);
    return _Census(photos, videos);
  }

  /// The access, which must be full or limited.
  Future<LibraryAccess> _readableAccess() async {
    final LibraryAccess level;
    try {
      level = await _source.access();
    } on LibraryPlatformFailed {
      rethrow;
    } on Object catch (cause) {
      throw LibraryPlatformFailed(cause.runtimeType.toString());
    }
    if (level != LibraryAccess.full && level != LibraryAccess.limited) {
      throw BackupCountUnavailable(level);
    }
    return level;
  }
}

final class _Pass {
  const _Pass(this.scope, this.result, this.settled);

  final AccountScope scope;
  final Future<_Census> result;

  /// Completes, never with an error, when the pass is over.
  final Future<void> settled;
}

/// What one pass saw: the id of each photo and each video and when it was taken, as
/// milliseconds since the epoch.
final class _Census {
  const _Census(this._photos, this._videos);

  final List<(String, int)> _photos;
  final List<(String, int)> _videos;

  int count({
    required DateTime? since,
    required bool videos,
    required Set<String>? picked,
  }) {
    final from = since?.millisecondsSinceEpoch;
    int within(List<(String, int)> items) => items
        .where(
          (item) =>
              (picked == null || picked.contains(item.$1)) &&
              (from == null || item.$2 >= from),
        )
        .length;
    return within(_photos) + (videos ? within(_videos) : 0);
  }
}
