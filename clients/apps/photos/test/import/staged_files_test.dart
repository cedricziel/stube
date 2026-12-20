import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/staged_files.dart';
import 'package:photos/import/staging_adoption.dart';
import 'package:photos/import/staging_area.dart';

import 'staging_support.dart';
import 'support.dart';

void main() {
  late World world;
  late StagingArea area;
  late ImportQueue queue;
  late ImportItemRow row;

  setUp(() async {
    world = World();
    area = world.area(ada);
    queue = await openQueue();
    await stage(area, 'b1', ['a'], size: 20);
    await (await area.batch('b1'))!.confirm(householdId: 'h1');
    await area.adopt('b1', queue);
    row = (await queue.items('b1')).single;
  });
  tearDown(() async {
    await queue.close();
    world.dispose();
  });

  Future<List<int>> hashRead(StagedFiles files) async {
    final reader = await files.open(row);
    final bytes = <int>[];
    try {
      for (var p = await reader.read(); p != null; p = await reader.read()) {
        bytes.addAll(p);
      }
    } finally {
      await reader.close();
    }
    return bytes;
  }

  test('reads_the_staged_copy_whole_and_from_any_offset', () async {
    final files = StagedFiles(area);
    File('${area.accountDirectory.path}/b1/${row.stagedName}')
        .writeAsBytesSync(List<int>.generate(20, (i) => i));

    expect(await hashRead(files), List<int>.generate(20, (i) => i));
    final part = await files.of(row).open(5, 10).expand((c) => c).toList();
    expect(part, [5, 6, 7, 8, 9, 10, 11, 12, 13, 14]);
  });

  test('a_link_in_place_of_the_staged_file_is_never_followed', () async {
    final secret = File('${world.root.path}/secret')..writeAsBytesSync([1, 2]);
    final path = '${area.accountDirectory.path}/b1/${row.stagedName}';
    File(path).deleteSync();
    Link(path).createSync(secret.path);
    final files = StagedFiles(area);

    expect(await hashRead(files), isEmpty);
    await expectLater(
      files.of(row).open(0, 2).toList(),
      throwsA(isA<FileSystemException>()),
    );
  });

  test('a_name_that_climbs_out_of_the_batch_is_never_opened', () async {
    File('${area.accountDirectory.path}/outside')
        .writeAsBytesSync(List<int>.filled(20, 9));
    final forged = await queue.addItem(
      id: 'forged',
      batchId: 'b1',
      part: 'single',
      stagedName: '../outside',
      displayName: 'x.jpg',
      mediaType: 'image/jpeg',
      size: 20,
    );
    final files = StagedFiles(area);
    final reader = await files.open(forged);

    expect(await reader.read(), isNull);
    await reader.close();
    await expectLater(
      files.of(forged).open(0, 20).toList(),
      throwsA(isA<FileSystemException>()),
    );
  });
}
