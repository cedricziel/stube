import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/import_queue.dart';

import 'foreground_support.dart';

// A staged tree whose directories are replaced by links after the share was
// adopted must never be read through: the bytes outside stay unread.
void main() {
  late Harness h;
  late Directory outside;
  final sentinel = List<int>.filled(40, 9);

  setUp(() async {
    h = await Harness.open();
    h.bridge.items = 1;
    h.bridge.declared[0] = 40;
    outside = Directory('${h.rig.stagingWorld.root.path}-outside')
      ..createSync();
  });
  tearDown(() async {
    await h.dispose();
    if (outside.existsSync()) outside.deleteSync(recursive: true);
  });

  Future<ImportItemRow> adopted() async {
    await h.intake.confirm(await h.stage());
    return (await h.rig.queue.items('b1')).single;
  }

  // Moves the real [level] directory away and puts a link in its place that
  // leads to a copy of the layout holding the sentinel bytes.
  void swap(String level) {
    final account = h.rig.area.accountDirectory;
    final name = account.uri.pathSegments.where((s) => s.isNotEmpty).last;
    final target = switch (level) {
      'batch' => Directory('${account.path}/b1'),
      'account' => account,
      _ => account.parent,
    };
    final copy = Directory('${outside.path}/$level')
      ..createSync(recursive: true);
    final leaf = switch (level) {
      'batch' => File('${copy.path}/s0'),
      'account' => File('${copy.path}/b1/s0'),
      _ => File('${copy.path}/$name/b1/s0'),
    };
    leaf.parent.createSync(recursive: true);
    leaf.writeAsBytesSync(sentinel);
    target.renameSync('${outside.path}/moved-$level');
    Link(target.path).createSync(copy.path);
  }

  bool sentinelSent() =>
      h.server.seen.any((r) => r.method == 'PATCH' && r.body.contains(9));

  for (final level in ['batch', 'account', 'server']) {
    group('the $level directory replaced by a link', () {
      test(
        'before_hashing_the_item_is_unreadable_and_nothing_outside_is_read',
        () async {
          final item = await adopted();
          swap(level);

          await h.planner.plan('b1');

          final row = (await h.rig.queue.item(item.id))!;
          expect(row.state, 'held');
          expect(h.rig.plannerServer.lookups, isEmpty, reason: 'never hashed');
          expect(h.server.seen, isEmpty);
        },
      );

      test('between_hash_and_upload_the_upload_read_is_refused', () async {
        final item = await adopted();
        await h.planner.plan('b1');
        expect((await h.rig.queue.item(item.id))!.state, 'uploading');
        swap(level);

        final out = await h.uploader.upload(item.id);

        expect(out.reason, 'unreadable');
        expect(sentinelSent(), isFalse);
        expect(h.server.seen.where((r) => r.method == 'PATCH'), isEmpty);
      });
    });
  }

  test('a_replacement_between_two_chunks_stops_the_next_chunk_read', () async {
    final item = await adopted();
    await h.planner.plan('b1');
    final release = h.server.hold((s) => s.method == 'PATCH');
    final done = h.uploader.upload(item.id);
    await h.server.held!.future;
    swap('batch');
    release();

    final out = await done;

    expect(out.reason, 'unreadable');
    expect(sentinelSent(), isFalse);
    expect(
      h.server.seen.where((r) => r.method == 'PATCH'),
      hasLength(1),
      reason: 'only the chunk read before the swap went out',
    );
  });

  test('an_unchanged_tree_still_hashes_and_uploads', () async {
    final item = await adopted();

    await h.planner.plan('b1');
    final out = await h.uploader.upload(item.id);

    expect(out.step.name, anyOf('uploaded', 'alreadyPresent'));
    expect(h.server.present, hasLength(1));
  });
}
