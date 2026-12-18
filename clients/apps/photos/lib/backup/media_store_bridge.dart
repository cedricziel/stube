import 'package:flutter/services.dart';

/// One MediaStore volume as the device lists it now.
final class MediaStoreVolume {
  /// A volume [name] (`external_primary`, an SD card's id) at [version].
  const MediaStoreVolume({required this.name, required this.version});

  /// `MediaStore.getExternalVolumeNames`.
  final String name;

  /// `MediaStore.getVersion(context, name)`; empty when it could not be read,
  /// which no identity is ever made under (the volume counts as unavailable).
  final String version;
}

/// One photo or video of one volume, as MediaStore stores it.
final class MediaStoreRow {
  /// A row with MediaStore's own column values.
  const MediaStoreRow({
    required this.mediaId,
    required this.isVideo,
    required this.displayName,
    required this.dateAddedSeconds,
    required this.dateModifiedSeconds,
    this.dateTakenMillis,
  });

  /// `_ID`; only unique within one volume and one version of it.
  final int mediaId;

  /// `MEDIA_TYPE_VIDEO` rather than `MEDIA_TYPE_IMAGE`.
  final bool isVideo;

  /// `_DISPLAY_NAME`, empty when the store has none.
  final String displayName;

  /// `DATE_ADDED`, seconds since the epoch: when the item entered the store.
  final int dateAddedSeconds;

  /// `DATE_MODIFIED`, seconds since the epoch.
  final int dateModifiedSeconds;

  /// `DATE_TAKEN`, milliseconds since the epoch, when the store has one.
  final int? dateTakenMillis;
}

/// What one read of a volume answered.
sealed class MediaStorePage {
  const MediaStorePage();
}

/// The next rows of the volume, newest first (`DATE_ADDED`, then `_ID`,
/// descending); fewer than asked for means the end.
final class MediaStoreRows extends MediaStorePage {
  /// Rows read under the version the call named.
  const MediaStoreRows(this.rows);

  /// The rows.
  final List<MediaStoreRow> rows;
}

/// The volume is not listed any more or its version is no longer the one the
/// call named, before or after the read: the rows' ids may name other items.
final class MediaStoreVolumeChanged extends MediaStorePage {
  /// The volume's namespace is gone.
  const MediaStoreVolumeChanged();
}

/// What opening one item for reading answered.
sealed class MediaStoreOpen {
  const MediaStoreOpen();
}

/// The item is open; read it through [handle] and close it.
final class MediaStoreOpened extends MediaStoreOpen {
  /// An open item under [handle].
  const MediaStoreOpened(this.handle);

  /// The native stream's handle.
  final int handle;
}

/// The volume is not listed or its version is not the one the call named.
final class MediaStoreOpenVolumeChanged extends MediaStoreOpen {
  /// The volume's namespace is gone.
  const MediaStoreOpenVolumeChanged();
}

/// The store cannot hand out the item's original bytes (an image's location
/// metadata would be redacted without the media-location permission).
final class MediaStoreOriginalUnavailable extends MediaStoreOpen {
  /// Reading would not give the original.
  const MediaStoreOriginalUnavailable();
}

/// The Kotlin side of the backup's Android library read: which volumes there
/// are, a volume's photos and videos, and one item's bytes. It cannot ask for
/// access; with a selection (partial access) MediaStore itself returns only
/// the selected items.
abstract interface class MediaStoreBridge {
  /// The mounted external volumes with their versions.
  Future<List<MediaStoreVolume>> volumes();

  /// Up to [limit] rows of [volume] from [offset], read only while the
  /// volume's version is still [version].
  Future<MediaStorePage> page({
    required String volume,
    required String version,
    required int offset,
    required int limit,
  });

  /// Opens item [mediaId] of [volume] through that volume's own content URI
  /// (the video's when [video], else the image's), only while the volume's
  /// version is still [version]; the original bytes, never a redacted copy.
  Future<MediaStoreOpen> open({
    required String volume,
    required String version,
    required int mediaId,
    required bool video,
  });

  /// Up to [max] more bytes of an open item; empty at its end, null when the
  /// volume's version changed since it was opened.
  Future<Uint8List?> read(int handle, {required int max});

  /// Releases [handle]; safe to call again.
  Future<void> close(int handle);
}

/// [MediaStoreBridge] over the app's own method channel
/// (`MediaStoreBridgePlugin.kt`).
final class MethodChannelMediaStoreBridge implements MediaStoreBridge {
  /// The bridge on the app's channel.
  const MethodChannelMediaStoreBridge();

  static const _channel = MethodChannel('dev.stube.photos/media_store');

  @override
  Future<List<MediaStoreVolume>> volumes() async {
    final answer = await _channel.invokeListMethod<Map<Object?, Object?>>(
      'volumes',
    );
    return [
      for (final entry in answer ?? const <Map<Object?, Object?>>[])
        if (entry['name'] case final String name when name.isNotEmpty)
          MediaStoreVolume(
            name: name,
            version: entry['version'] is String
                ? entry['version']! as String
                : '',
          ),
    ];
  }

  @override
  Future<MediaStorePage> page({
    required String volume,
    required String version,
    required int offset,
    required int limit,
  }) async {
    final answer = await _channel.invokeMapMethod<String, Object?>('page', {
      'volume': volume,
      'version': version,
      'offset': offset,
      'limit': limit,
    });
    if (answer == null) return const MediaStoreRows([]);
    if (answer['changed'] == true) return const MediaStoreVolumeChanged();
    final raw = answer['rows'];
    return MediaStoreRows([
      if (raw is List)
        for (final entry in raw)
          if (entry is Map<Object?, Object?>)
            ...switch (_row(entry)) {
              final MediaStoreRow row => [row],
              null => const <MediaStoreRow>[],
            },
    ]);
  }

  @override
  Future<MediaStoreOpen> open({
    required String volume,
    required String version,
    required int mediaId,
    required bool video,
  }) async {
    final answer = await _channel.invokeMapMethod<String, Object?>('open', {
      'volume': volume,
      'version': version,
      'id': mediaId,
      'video': video,
    });
    if (answer?['handle'] case final int handle) {
      return MediaStoreOpened(handle);
    }
    if (answer?['original'] == false) {
      return const MediaStoreOriginalUnavailable();
    }
    return const MediaStoreOpenVolumeChanged();
  }

  @override
  Future<Uint8List?> read(int handle, {required int max}) async {
    final answer = await _channel.invokeMapMethod<String, Object?>('read', {
      'handle': handle,
      'max': max,
    });
    return answer?['bytes'] is Uint8List
        ? answer!['bytes']! as Uint8List
        : null;
  }

  @override
  Future<void> close(int handle) =>
      _channel.invokeMethod<void>('close', {'handle': handle});
}

MediaStoreRow? _row(Map<Object?, Object?> raw) {
  final id = raw['id'];
  final added = raw['added'];
  final modified = raw['modified'];
  if (id is! int || added is! int || modified is! int) return null;
  final name = raw['name'];
  final taken = raw['taken'];
  return MediaStoreRow(
    mediaId: id,
    isVideo: raw['video'] == true,
    displayName: name is String ? name : '',
    dateAddedSeconds: added,
    dateModifiedSeconds: modified,
    dateTakenMillis: taken is int ? taken : null,
  );
}
