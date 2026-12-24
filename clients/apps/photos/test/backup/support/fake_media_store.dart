import 'dart:typed_data';

import 'package:photos/backup/media_store_bridge.dart';

MediaStoreRow row(
  int id,
  String name, {
  required int added,
  bool video = false,
  int modified = 1772409600,
  int? taken,
  String? bucket,
  String? bucketName,
}) => MediaStoreRow(
  mediaId: id,
  isVideo: video,
  displayName: name,
  dateAddedSeconds: added,
  dateModifiedSeconds: modified,
  dateTakenMillis: taken,
  bucketId: bucket,
  bucketName: bucketName,
);

/// What the Kotlin side promises: rows of one volume under the version it was
/// asked about, newest first (`date_added DESC, _id DESC`), or "changed".
class FakeMediaStore implements MediaStoreBridge {
  FakeMediaStore(this.volumeList, this.rows);

  List<MediaStoreVolume> volumeList;
  final Map<String, List<MediaStoreRow>> rows;
  final List<String> calls = [];

  /// Volume name → how many page calls it answers before its version moves on.
  final Map<String, int> versionChangesAfter = {};
  Object? volumesFailure;

  /// The bytes of `<volume>/<id>`.
  final Map<String, Uint8List> content = {};

  /// Every `open` the bridge got: `<volume>:<version>:<id>:photo|video`.
  final List<String> opens = [];

  /// Handles opened and closed, in order.
  final List<int> opened = [];
  final List<int> closed = [];

  /// Reads that answer before the volume's version moves on.
  int? readsBeforeChange;

  /// The store cannot hand out the unredacted original.
  bool originalUnavailable = false;
  Object? readFailure;

  /// Items whose reads fail, by media id.
  final Set<int> failReadsOf = {};
  final Map<int, int> _idOf = {};
  final Map<int, (Uint8List, int)> _open = {};

  @override
  Future<List<MediaStoreVolume>> volumes() async {
    calls.add('volumes');
    final failure = volumesFailure;
    if (failure != null) throw failure;
    return volumeList;
  }

  @override
  Future<MediaStorePage> page({
    required String volume,
    required String version,
    required int offset,
    required int limit,
  }) async {
    calls.add('page:$volume:$version:$offset:$limit');
    final left = versionChangesAfter[volume];
    if (left != null) {
      if (left <= 0) return const MediaStoreVolumeChanged();
      versionChangesAfter[volume] = left - 1;
    }
    final listed = volumeList.where((v) => v.name == volume).toList();
    if (listed.isEmpty || listed.single.version != version) {
      return const MediaStoreVolumeChanged();
    }
    final all = [...?rows[volume]]
      ..sort((a, b) {
        final byDate = b.dateAddedSeconds.compareTo(a.dateAddedSeconds);
        return byDate != 0 ? byDate : b.mediaId.compareTo(a.mediaId);
      });
    final end = offset + limit > all.length ? all.length : offset + limit;
    return MediaStoreRows(
      offset >= all.length ? const [] : all.sublist(offset, end),
    );
  }

  @override
  Future<MediaStoreOpen> open({
    required String volume,
    required String version,
    required int mediaId,
    required bool video,
  }) async {
    opens.add('$volume:$version:$mediaId:${video ? 'video' : 'photo'}');
    final listed = volumeList.where((v) => v.name == volume).toList();
    if (listed.isEmpty || listed.single.version != version) {
      return const MediaStoreOpenVolumeChanged();
    }
    // Only an image can be handed out redacted; a video has no location to lose.
    if (originalUnavailable && !video) {
      return const MediaStoreOriginalUnavailable();
    }
    final bytes = content['$volume/$mediaId'];
    if (bytes == null) throw StateError('no such item');
    final handle = opened.length + 1;
    opened.add(handle);
    _open[handle] = (bytes, 0);
    _idOf[handle] = mediaId;
    return MediaStoreOpened(handle);
  }

  @override
  Future<Uint8List?> read(int handle, {required int max}) async {
    final failure = readFailure;
    if (failure != null) throw failure;
    if (failReadsOf.contains(_idOf[handle])) throw StateError('read failed');
    final left = readsBeforeChange;
    if (left != null) {
      if (left <= 0) return null;
      readsBeforeChange = left - 1;
    }
    final (bytes, at) = _open[handle]!;
    final end = at + max > bytes.length ? bytes.length : at + max;
    _open[handle] = (bytes, end);
    return Uint8List.sublistView(bytes, at, end);
  }

  @override
  Future<void> close(int handle) async {
    closed.add(handle);
    _open.remove(handle);
  }
}
