import 'dart:io';

import 'package:drift/native.dart';
import 'package:photos/import/import_queue.dart';

/// Makes the queue file [file] for [scope] and records the given batches in it, as the import
/// would have: `(id, household)` pairs, each confirmed and holding one item. Closes it again.
Future<void> seedQueue(
  File file,
  AccountScope scope, {
  List<(String, String)> batches = const [],
}) async {
  file.parent.createSync(recursive: true);
  final q = await ImportQueue.open(NativeDatabase(file), scope);
  final t = DateTime.utc(2026, 1, 1);
  for (final (index, (id, household)) in batches.indexed) {
    await q.createBatch(
      id: id,
      owner: scope,
      householdId: household,
      createdAt: t.add(Duration(days: index)),
      confirmedAt: t.add(Duration(days: index)),
    );
    await q.addItem(
      id: '$id-i',
      batchId: id,
      part: 'single',
      stagedName: '$id.bin',
      displayName: '$id.jpg',
      mediaType: 'image/jpeg',
      size: 4,
    );
  }
  await q.close();
}

/// Every file under [root] with its size, to show a read left nothing behind.
Map<String, int> filesUnder(Directory root) => {
  if (root.existsSync())
    for (final e in root.listSync(recursive: true, followLinks: false))
      if (e is File) e.path: e.lengthSync(),
};
