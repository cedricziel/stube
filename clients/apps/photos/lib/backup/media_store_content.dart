import 'dart:typed_data';

import 'library_identity.dart';
import 'library_source.dart';
import 'media_store_bridge.dart';

/// The identity no longer names the item it was made for: its volume is gone
/// ([IdentityCurrency.unavailable]) or listed under another version
/// ([IdentityCurrency.stale]), so its id may be another file. Nothing was
/// read, or the read stopped; the item is for the next scan to find again.
final class LibraryIdentityNotCurrent implements Exception {
  /// A refusal because the identity is [currency].
  const LibraryIdentityNotCurrent(this.currency);

  /// Stale or unavailable, never current.
  final IdentityCurrency currency;

  @override
  String toString() => 'LibraryIdentityNotCurrent';
}

/// Why an item's original could not be read, as the ledger keeps it for its row.
enum OriginalWait {
  /// Android would hand the image out without its location.
  location('location-access'),

  /// The phone, or its cloud, did not hand it out, and did not say why.
  unreadable('original-unavailable'),

  /// Fetching it needs a network the phone did not have.
  offline('original-offline'),

  /// The phone had no room to prepare it.
  phoneFull('original-phone-full'),

  /// iCloud did not deliver it.
  cloud('original-icloud'),

  /// The phone handed out another file than the edited version.
  edit('original-edit'),

  /// The app did not ask for it: the network rule no longer allows the read.
  notAllowed(null);

  const OriginalWait(this.problem);

  /// The row's problem code, or null when the item has none of its own.
  final String? problem;
}

/// Put before a resource's name to ask for the untouched resource of an edited item.
const uneditedResource = 'unedited:';

/// Put before a shared photo's resource name to have it read by the phone's other route, after
/// the first one gave another item's file.
const otherRouteResource = 'other-route:';

/// The store would not give the item's original bytes, so backing it up would
/// store something other than what the person took (an image without its
/// location metadata). Nothing was read.
final class LibraryOriginalUnavailable implements Exception {
  /// The fixed-code refusal.
  const LibraryOriginalUnavailable([
    this.reason = OriginalWait.unreadable,
    this.systemError,
  ]) : noRender = false;

  /// An edited item with no edited version to copy: its untouched resource can be asked for.
  const LibraryOriginalUnavailable.noRender()
    : reason = OriginalWait.edit,
      systemError = null,
      noRender = true;

  /// Whether there is no edited version at all, rather than one that did not arrive.
  final bool noRender;

  /// Why it waits.
  final OriginalWait reason;

  /// The system's error domain and code, as `domain.code`, or a short code of the app's own,
  /// when the reason alone does not say enough.
  final String? systemError;

  /// The row's problem code: the reason's, followed by [systemError] when there is one.
  String? get problem =>
      systemError == null ? reason.problem : '${reason.problem}:$systemError';

  @override
  String toString() => 'LibraryOriginalUnavailable';
}

/// Reads a backup resource's bytes on Android (mobile-apps 12.2) through its
/// own volume's content, only while its identity is current.
///
/// * The identity is parsed as the Android tuple, never as a bare id; the
///   volume must be listed under the identity's version before anything is
///   opened, the native side checks the version again as it opens, and a
///   version that moves while reading stops the stream with
///   [LibraryIdentityNotCurrent] instead of finishing on bytes of another
///   file.
/// * The bytes pass through untouched, in chunks of [chunkSize]. The handle is
///   closed however the stream ends, including when the reader cancels.
/// * Android has the resources `photo` and `video`; a Live Photo's video or a
///   RAW alternate does not exist here ([LibraryOpenUnsupported]).
/// * Failures carry only the runtime type of what was thrown.
final class MediaStoreContent implements LibraryContent {
  /// Content over [_bridge], read [chunkSize] bytes at a time.
  MediaStoreContent(this._bridge, {this.chunkSize = 256 * 1024})
    : assert(chunkSize > 0, 'chunkSize must be positive');

  final MediaStoreBridge _bridge;

  /// The most bytes one native read returns.
  final int chunkSize;

  /// The bytes of [resource] of the asset named [localId] (an
  /// [AndroidMediaIdentity.canonical]).
  @override
  Stream<List<int>> open(String localId, String resource) async* {
    final handle = await _openHandle(localId, resource);
    try {
      while (true) {
        final Uint8List? chunk = await _guard(
          () => _bridge.read(handle, max: chunkSize),
        );
        if (chunk == null) {
          throw const LibraryIdentityNotCurrent(IdentityCurrency.stale);
        }
        if (chunk.isEmpty) return;
        yield chunk;
      }
    } finally {
      try {
        await _bridge.close(handle);
      } on Object {
        // The read's own outcome is what the caller needs; a handle that will
        // not close is released with the engine.
      }
    }
  }

  // Parses the identity, checks it is current and opens the handle; everything that can refuse
  // the read before a byte moves. Kept out of the generator in [open]: the release (AOT) compiler
  // of Flutter 3.50.1 aborts in register allocation on the two together.
  Future<int> _openHandle(String localId, String resource) async {
    final video = switch (resource) {
      'photo' => false,
      'video' => true,
      _ => throw const LibraryOpenUnsupported(),
    };
    final AndroidMediaIdentity identity;
    try {
      identity = LibraryIdentity.parse(
        localId,
        platform: LibraryPlatform.android,
      ) as AndroidMediaIdentity;
    } on Object catch (cause) {
      throw LibraryPlatformFailed(cause.runtimeType.toString());
    }
    final listed = await _guard(_bridge.volumes);
    final version = listed
        .where((v) => v.name == identity.volume)
        .map((v) => v.version)
        .firstOrNull;
    final currency = identity.currency(version);
    if (currency != IdentityCurrency.current) {
      throw LibraryIdentityNotCurrent(currency);
    }
    final opened = await _guard(
      () => _bridge.open(
        volume: identity.volume,
        version: identity.version,
        mediaId: int.parse(identity.mediaId),
        video: video,
      ),
    );
    return switch (opened) {
      MediaStoreOpenVolumeChanged() => throw const LibraryIdentityNotCurrent(
        IdentityCurrency.stale,
      ),
      MediaStoreOriginalUnavailable() => throw const LibraryOriginalUnavailable(
        OriginalWait.location,
      ),
      MediaStoreOpened(handle: final h) => h,
    };
  }

  Future<T> _guard<T>(Future<T> Function() call) async {
    try {
      return await call();
    } on Object catch (cause) {
      throw LibraryPlatformFailed(cause.runtimeType.toString());
    }
  }
}
