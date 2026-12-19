import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/staging_area.dart';

import 'staging_support.dart';
import 'support.dart';

void main() {
  late World world;
  late StagingArea area;
  setUp(() {
    world = World();
    area = world.area(ada);
  });
  tearDown(() => world.dispose());

  test(
    'existing_confirmed_bytes_survive_a_duplicate_staging_attempt',
    () async {
      await stage(area, 'b1', ['a', 'b'], size: 25);
      await (await area.batch('b1'))!.confirm(householdId: 'h1');
      final dir = (await area.batch('b1'))!.directory;
      final manifest = File('${dir.path}/manifest.json').readAsStringSync();

      // The same batch id again, with a stream that fails halfway.
      await expectLater(
        area.stageShare('b1', [
          custom('a', () async* {
            yield [1, 2, 3];
            throw StateError('unreadable');
          }),
        ]),
        throwsA(isA<StagingBatchExists>()),
      );
      await expectLater(
        area.stageShare('b1', [incoming('z')]),
        throwsA(isA<StagingBatchExists>()),
      );
      await expectLater(
        area.beginBatch('b1'),
        throwsA(isA<StagingBatchExists>()),
      );

      expect(File('${dir.path}/manifest.json').readAsStringSync(), manifest);
      expect(File('${dir.path}/a').lengthSync(), 25);
      expect(File('${dir.path}/b').lengthSync(), 25);
      expect((await area.batch('b1'))!.manifest.phase, StagingPhase.confirmed);
    },
  );

  test('duplicate_and_reserved_item_ids_are_rejected', () async {
    final cases = <String, List<String>>{
      'same id twice': ['a', 'a'],
      'differs only by case': ['a', 'A'],
      'the lease file': ['LEASE'],
      'the lease file, lower case': ['lease'],
      'the manifest, any case': ['Manifest.JSON'],
      'a temporary name': ['a.tmp'],
    };
    for (final MapEntry(:key, :value) in cases.entries) {
      expect(
        () => area.stageShare('b-${key.hashCode.abs()}', [
          for (final id in value) incoming(id),
        ]),
        throwsArgumentError,
        reason: key,
      );
    }
    // Nothing was created by any of them.
    expect(await area.stagedBytes(), 0);
    expect(world.root.listSync(recursive: true).whereType<File>(), isEmpty);
  });

  test(
    'a_symlink_in_the_account_dir_is_not_followed_by_size_counting_or_claiming',
    () async {
      if (Platform.isWindows) return;
      await stage(area, 'b1', ['a']);
      final account = (await area.batch('b1'))!.directory.parent;
      final outside = Directory('${world.root.path}-outside')..createSync();
      addTearDown(() => outside.deleteSync(recursive: true));
      File('${outside.path}/secret')
          .writeAsBytesSync(List<int>.filled(1000, 1));
      Link('${account.path}/evil').createSync(outside.path);

      // The 1000 outside bytes are not this account's staging.
      expect(await area.stagedBytes(), 10);
      // A batch id that is a link is taken, never entered or replaced.
      await expectLater(
        area.stageShare('evil', [incoming('x')]),
        throwsA(isA<StagingBatchExists>()),
      );
      expect(File('${outside.path}/secret').lengthSync(), 1000);
      expect(outside.listSync(), hasLength(1));
    },
  );

  test('manifest_must_describe_its_own_directory', () async {
    await stage(area, 'b1', ['a', 'b']);
    final dir = (await area.batch('b1'))!.directory;
    final file = File('${dir.path}/manifest.json');
    final good = jsonDecode(file.readAsStringSync()) as Map<String, Object?>;

    Future<void> expectInvalid(
      String why,
      void Function(Map<String, Object?>) edit,
    ) async {
      final bad = jsonDecode(jsonEncode(good)) as Map<String, Object?>;
      edit(bad);
      file.writeAsStringSync(jsonEncode(bad));
      await expectLater(
        area.batch('b1'),
        throwsA(isA<StagingManifestInvalid>()),
        reason: why,
      );
    }

    List<Map<String, Object?>> items(Map<String, Object?> m) =>
        (m['items']! as List<Object?>).cast<Map<String, Object?>>();
    await expectInvalid(
      'batch id is not the directory',
      (m) => m['batch_id'] = 'other',
    );
    await expectInvalid('owner is another account', (m) => m['owner'] = 'x/y');
    await expectInvalid(
      'item id with a separator',
      (m) => items(m)[0]['id'] = '../a',
    );
    await expectInvalid('reserved item id', (m) => items(m)[0]['id'] = 'lease');
    await expectInvalid('duplicate item ids', (m) => items(m)[1]['id'] = 'a');
    await expectInvalid(
      'ids differing by case',
      (m) => items(m)[1]['id'] = 'A',
    );
    file.writeAsStringSync(jsonEncode(good));
    expect((await area.batch('b1'))!.manifest.items, hasLength(2));
  });
}
