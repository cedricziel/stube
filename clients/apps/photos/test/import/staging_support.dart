import 'dart:io';

import 'package:photos/import/import_queue.dart';
import 'package:photos/import/staging_area.dart';

const gib = 1024 * 1024 * 1024;

/// A clock the test moves by hand and a free-space reading it sets.
final class World {
  World() : root = Directory.systemTemp.createTempSync('staging-');

  final Directory root;
  DateTime now = DateTime.utc(2026, 3, 1, 12);

  /// Free bytes before anything is staged.
  int free = 100 * gib;

  void advance(Duration by) => now = now.add(by);

  StagingArea area(
    AccountScope scope, {
    StagingBounds bounds = const StagingBounds(),
    int epoch = 0,
    Future<int> Function()? freeSpace,
  }) => StagingArea(
    root: root,
    scope: scope,
    bounds: bounds,
    epoch: epoch,
    now: () => now,
    freeSpace: freeSpace ?? () async => free - _written(),
  );

  // The disk gets fuller as files are staged, like a real one.
  int _written() {
    var total = 0;
    for (final f in root.listSync(recursive: true, followLinks: false)) {
      if (f is! File) continue;
      if (const {
        'manifest.json',
        'manifest.json.tmp',
        'lease',
        'lease.tmp',
      }.contains(f.uri.pathSegments.last)) {
        continue;
      }
      try {
        total += f.lengthSync();
      } on FileSystemException {
        // Renamed or removed by a copy running at the same time.
      }
    }
    return total;
  }

  void dispose() => root.deleteSync(recursive: true);
}

IncomingItem incoming(
  String id, {
  int size = 10,
  String part = 'single',
  String? groupId,
  int? declaredSize,
}) => IncomingItem(
  id: id,
  displayName: 'IMG_$id.jpg',
  mediaType: 'image/jpeg',
  part: part,
  groupId: groupId,
  size: declaredSize ?? size,
  open: () => Stream.value(List<int>.filled(size, 7)),
);

/// Stages [ids] as one share and returns what was staged.
Future<ShareStaged> stage(
  StagingArea area,
  String batchId,
  List<String> ids, {
  int size = 10,
  List<String> waiting = const [],
}) async {
  final result = await area.stageShare(batchId, [
    for (final id in ids) incoming(id, size: size),
  ], waiting: waiting);
  return result as ShareStaged;
}

/// An item whose stream the test controls: [open] counts how often it is read.
IncomingItem custom(
  String id,
  Stream<List<int>> Function() stream, {
  int size = -1,
}) => IncomingItem(
  id: id,
  displayName: 'IMG_$id.jpg',
  mediaType: 'image/jpeg',
  part: 'single',
  size: size,
  open: stream,
);

/// [total] bytes in chunks of [chunk], produced lazily and never held.
Stream<List<int>> bytesOf(int total, {int chunk = 64 * 1024}) async* {
  var left = total;
  while (left > 0) {
    final n = left < chunk ? left : chunk;
    left -= n;
    yield List<int>.filled(n, 3);
    await Future<void>.delayed(Duration.zero);
  }
}
