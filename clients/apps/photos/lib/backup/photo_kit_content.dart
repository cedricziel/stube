import 'dart:async';
import 'dart:io';

import 'package:flutter/services.dart' show PlatformException;
import 'package:photo_manager/photo_manager.dart';

import 'icloud_download.dart';
import 'library_identity.dart';
import 'library_source.dart';
import 'media_store_content.dart';

/// The calls the backup makes of PhotoKit through `photo_manager`. The plugin refuses them on
/// anything but an Apple device, so tests stand in here.
class PhotoKit {
  /// The plugin's own calls.
  const PhotoKit();

  /// Whether the asset has an edit.
  Future<bool> isEdited(AssetEntity entity) =>
      DarwinAsset(entity).hasAdjustments;

  /// The untouched photo or video, written to a temporary file.
  Future<File?> originalFile(
    AssetEntity entity, {
    void Function(double fraction)? onProgress,
  }) => _reporting(
    onProgress,
    (handler) => DarwinAsset(entity).getBaseFile(progressHandler: handler),
  );

  /// `originFile`: the rendered edit when there is one, else the resource itself; the Live
  /// Photo's video when [pairedVideo].
  Future<File?> currentFile(
    AssetEntity entity, {
    required bool pairedVideo,
    void Function(double fraction)? onProgress,
  }) => _reporting(onProgress, (handler) async {
    final path = await PhotoManagerPlugin().getFullFile(
      entity.id,
      isOrigin: true,
      subtype: pairedVideo ? entity.subtype : 0,
      progressHandler: handler,
    );
    return path == null ? null : File(path);
  });

  // One for the app's life: the plugin keeps every handler's channel.
  static PMProgressHandler? _progress;

  // Runs [export], telling [onProgress] each time PhotoKit reports on the download.
  Future<T> _reporting<T>(
    void Function(double fraction)? onProgress,
    Future<T> Function(PMProgressHandler? handler) export,
  ) async {
    if (onProgress == null) return export(null);
    final handler = _progress ??= PMProgressHandler();
    final told = handler.stream.listen((now) => onProgress(now.progress));
    try {
      return await export(handler);
    } finally {
      await told.cancel();
    }
  }

  /// The file name of what [currentFile] stands for. It downloads nothing.
  Future<String> currentName(AssetEntity entity, {required bool pairedVideo}) =>
      PhotoManagerPlugin().getTitleAsync(
        entity,
        isOrigin: false,
        subtype: pairedVideo ? entity.subtype : 0,
      );

  /// The file name of the untouched resource. It downloads nothing.
  Future<String> originalName(AssetEntity entity) =>
      PhotoManagerPlugin().getTitleAsync(entity, isOrigin: true, subtype: 0);

  /// Deletes every temporary file the plugin wrote.
  Future<void> clearExports() => PhotoManager.clearFileCache();
}

/// Reads a backup resource's bytes on an iPhone through `photo_manager`, which writes them to
/// a temporary file of its own first. That file is deleted when the stream ends, however it
/// ends; the library is never written.
///
/// * An unedited item is its original resource, byte for byte.
/// * An edited item is its current rendition (mobile-apps D6, step 1). When the plugin cannot
///   write that and hands out another file instead, the item waits.
/// * An edited item with no rendition to copy says so, and its untouched resource can then be
///   asked for with [uneditedResource].
/// * With [otherRouteResource] an unedited photo comes from PhotoKit's image manager, whose
///   answer is the same bytes, instead of from its resource.
/// * The plugin always lets PhotoKit download an iCloud original and cannot cancel a download,
///   so the caller checks the network rule before it opens.
final class PhotoKitContent implements LibraryContent {
  /// Content read through [kit].
  PhotoKitContent({this.kit = const PhotoKit()});

  /// The plugin's calls.
  final PhotoKit kit;

  var _swept = false;

  /// The bytes, after an empty chunk for each report on an iCloud download: the whole file is
  /// fetched first, and whoever limits a silent read can then tell that it moves.
  @override
  Stream<List<int>> open(String localId, String resource) async* {
    final downloading = StreamController<List<int>>();
    final export = _export(localId, resource, (fraction) {
      if (downloading.isClosed) return;
      downloading.add(const []);
      iCloudDownload.value = (localId: localId, fraction: fraction);
    });
    unawaited(
      export
          .then<void>(
            (_) => downloading.close(),
            onError: (Object _) => downloading.close(),
          )
          .whenComplete(() {
            if (iCloudDownload.value?.localId == localId) {
              iCloudDownload.value = null;
            }
          }),
    );
    var fetched = false;
    try {
      yield* downloading.stream;
      final file = await export;
      fetched = true;
      try {
        yield* file.openRead();
      } finally {
        await _discard(file);
      }
    } finally {
      // Given up while downloading: the file that still arrives is not left behind.
      if (!fetched) {
        unawaited(export.then<void>(_discard, onError: (Object _) {}));
      }
    }
  }

  Future<File> _export(
    String localId,
    String resource,
    void Function(double fraction) onProgress,
  ) async {
    final unedited = resource.startsWith(uneditedResource);
    final otherRoute = resource.startsWith(otherRouteResource);
    final paired = switch (unedited
        ? resource.substring(uneditedResource.length)
        : otherRoute
        ? resource.substring(otherRouteResource.length)
        : resource) {
      'photo' || 'video' => false,
      'paired_video' => true,
      _ => throw const LibraryOpenUnsupported(),
    };
    final entity = await AssetEntity.fromId(localId);
    if (entity == null) {
      throw const LibraryIdentityNotCurrent(IdentityCurrency.stale);
    }
    File? file;
    var failure = const LibraryOriginalUnavailable();
    try {
      // What an export cut off by the end of the app left behind would be served as whole.
      if (!_swept) {
        await kit.clearExports();
        _swept = true;
      }
      final edited = !unedited && await kit.isEdited(entity);
      // The name costs no download. Asked first: an edit with no rendition would otherwise
      // fetch the original on every run, only to reject it.
      final expected = unedited
          ? await kit.originalName(entity)
          : edited
          ? await kit.currentName(entity, pairedVideo: paired)
          : null;
      if (edited && namesNoRendition(expected!)) {
        failure = const LibraryOriginalUnavailable.noRender();
      } else {
        file = paired || edited || otherRoute
            ? await kit.currentFile(
                entity,
                pairedVideo: paired,
                onProgress: onProgress,
              )
            : await kit.originalFile(entity, onProgress: onProgress);
        // The untouched resource is taken only when its name says which it is.
        if (file != null &&
            (expected == null ||
                expected.isNotEmpty && file.path.endsWith('_$expected'))) {
          return file;
        }
        failure = file != null
            ? const LibraryOriginalUnavailable(OriginalWait.edit)
            : const LibraryOriginalUnavailable(
                OriginalWait.unreadable,
                'no-file',
              );
      }
    } on Object catch (error) {
      failure = _why(error);
    }
    if (file != null) await _discard(file);
    // A failed export can leave a partial file behind, under a path the plugin would reuse.
    await kit.clearExports();
    throw failure;
  }

  // The plugin reports a system error as `Domain (code)`. Only that is kept: its message
  // names the item.
  static final _systemError = RegExp(r'^([A-Za-z0-9._]+) \((-?\d+)\)$');

  // NSURLError: timed out, no host, no connection, connection lost, DNS failed, not
  // connected, roaming off, data not allowed. Its other codes say nothing about the network.
  static const _offline = {
    -1001,
    -1003,
    -1004,
    -1005,
    -1006,
    -1009,
    -1018,
    -1020,
  };

  static LibraryOriginalUnavailable _why(Object error) {
    if (error is FileSystemException && error.osError?.errorCode == 28) {
      return const LibraryOriginalUnavailable(OriginalWait.phoneFull);
    }
    final match = error is PlatformException
        ? _systemError.firstMatch(error.code)
        : null;
    if (match == null) {
      return const LibraryOriginalUnavailable(OriginalWait.unreadable, 'other');
    }
    final domain = match.group(1)!;
    final code = int.parse(match.group(2)!);
    final reason = switch ((domain, code)) {
      // PHPhotosError: networkAccessRequired, networkError, notEnoughSpace.
      ('PHPhotosErrorDomain', 3164 || 3169) => OriginalWait.offline,
      ('NSURLErrorDomain', _) when _offline.contains(code) =>
        OriginalWait.offline,
      ('PHPhotosErrorDomain', 3305) ||
      ('NSCocoaErrorDomain', 640) ||
      ('NSPOSIXErrorDomain', 28) ||
      ('AVFoundationErrorDomain', -11807) => OriginalWait.phoneFull,
      ('CloudPhotoLibraryErrorDomain', _) => OriginalWait.cloud,
      _ => OriginalWait.unreadable,
    };
    if (reason != OriginalWait.unreadable && reason != OriginalWait.cloud) {
      return LibraryOriginalUnavailable(reason);
    }
    // Cut so that the row's problem code stays within its 64 characters.
    final tail = '.$code';
    final room = 64 - '${reason.problem}:'.length - tail.length;
    return LibraryOriginalUnavailable(
      reason,
      '${domain.length > room ? domain.substring(0, room) : domain}$tail',
    );
  }

  // Only ever a file in the app's own temporary folder.
  Future<void> _discard(File file) async {
    try {
      final path = await file.resolveSymbolicLinks();
      final temporary = await Directory.systemTemp.resolveSymbolicLinks();
      if (path.startsWith('$temporary/')) await file.delete();
    } on FileSystemException {
      // Already gone; the plugin's folder is emptied again before the next run reads.
    }
  }
}
