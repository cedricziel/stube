import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/staging_adoption.dart';
import 'package:photos/import/staging_area.dart';

import 'staging_support.dart';
import 'support.dart';

/// The manifest the iPhone Share extension writes is the app's own format (design D12): the golden file
/// is the one the extension's XCTest `test_a_manifest_made_for_the_golden_fixture_is_byte_identical`
/// makes, read here by the app's own parser.
void main() {
  const fixture = 'ios/ShareExtensionTests/Fixtures/confirmed-manifest.json';
  late World world;
  late StagingArea area;
  late ImportQueue queue;

  setUp(() async {
    world = World();
    area = world.area(ada);
    queue = await openQueue();
  });
  tearDown(() async {
    await queue.close();
    world.dispose();
  });

  /// Puts the golden manifest where the app looks (`<root>/<server-key>/<account-key>/<batch>`),
  /// with the one 1024-byte file it names, changed by [edit].
  Future<void> place(
    Map<String, Object?> Function(Map<String, Object?>) edit,
  ) async {
    final json =
        jsonDecode(File(fixture).readAsStringSync()) as Map<String, Object?>;
    final batch = Directory('${area.accountDirectory.path}/${json['batch_id']}')
      ..createSync(recursive: true);
    File('${batch.path}/manifest.json')
        .writeAsStringSync(jsonEncode(edit(json)));
    File('${batch.path}/i0').writeAsBytesSync(List.filled(1024, 0x5a));
  }

  test(
    'the_extensions_golden_manifest_is_a_confirmed_batch_of_the_app',
    () async {
      await place((json) => json);
      final waiting = await area.pendingAdoption();
      expect(
        [for (final w in waiting) w.batchId],
        ['11111111-2222-4333-8444-555555555555'],
      );
      expect(waiting.single.itemCount, 1);
      expect(await area.adopt(waiting.single.batchId, queue), isTrue);
      final items = await queue.items(waiting.single.batchId);
      expect(items.single.displayName, 'IMG_1.heic');
      expect(items.single.mediaType, 'image/heic');
      expect(items.single.size, 1024);
    },
  );

  test('an_unconfirmed_manifest_of_the_extension_is_never_picked_up', () async {
    await place(
      (json) => {...json, 'phase': 'unconfirmed', 'confirmed_at': null},
    );
    expect(await area.pendingAdoption(), isEmpty);
    await place((json) => {...json, 'phase': 'staging', 'confirmed_at': null});
    expect(await area.pendingAdoption(), isEmpty);
  });

  test('the_keys_only_the_extension_writes_do_not_trouble_the_app', () async {
    await place(
      (json) => {...json, 'origin': 'share-extension', 'sign_in': 'x'},
    );
    expect(await area.pendingAdoption(), hasLength(1));
  });

  test('a_manifest_for_another_owner_is_not_the_apps_to_take', () async {
    await place((json) => {...json, 'owner': 'someone/else'});
    expect(await area.pendingAdoption(), isEmpty);
  });
}
