// Reading a pending Continue after a restart (mobile-apps 17.2): the real record, written by the
// real registration, is found; a missing, finished, new-device or unreadable one is not offered.
// Reading changes nothing.
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/account_scope.dart';
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/backup/backup_registration.dart';
import 'package:photos/backup/pending_continue.dart';

import 'support/pending_continue_fixture.dart';

void main() {
  test(
    'a_pending_continue_is_found_with_its_folder_policy_and_start_day',
    () async {
      final f = await fixtureForTest();
      final folder = f.folder('Anna');
      final since = DateTime(2026, 2, 3);
      await f.prepareContinue(
        folder,
        policy: const BackupPolicy(
          cellular: CellularUse.photosAndVideos,
          includeVideos: false,
          onlyWhileCharging: true,
        ),
        since: since,
      );

      final read = await readPendingContinue(f.durable, f.scope);

      final found = read as PendingContinueFound;
      expect(found.setup.continueFolder?.id, folder.id);
      expect(found.setup.continueFolder?.name, 'Anna');
      expect(found.setup.household, fixtureHousehold);
      expect(found.setup.policy.cellular, CellularUse.photosAndVideos);
      expect(found.setup.policy.onlyWhileCharging, isTrue);
      expect(found.setup.policy.includeVideos, isFalse);
      expect(found.setup.since, since);
      expect(found.setup.state, BackupSetupState.pending);
    },
  );

  test('reading_changes_nothing', () async {
    final f = await fixtureForTest();
    await f.prepareContinue(f.folder('Anna'));
    final before = f.record;
    final names = f.durable.listSync().map((e) => e.path).toList()..sort();

    await readPendingContinue(f.durable, f.scope);
    await readPendingContinue(f.durable, f.scope);

    expect(f.record, before);
    expect(f.durable.listSync().map((e) => e.path).toList()..sort(), names);
  });

  test('no_record_is_nothing_pending', () async {
    final f = await fixtureForTest();

    expect(
      await readPendingContinue(f.durable, f.scope),
      isA<NoPendingContinue>(),
    );
    expect(f.setupFile.existsSync(), isFalse);
  });

  test('a_finished_continue_is_nothing_pending', () async {
    final f = await fixtureForTest();
    await f.prepareContinue(f.folder('Anna'));
    f.rewrite((json) => json['state'] = 'complete');

    expect(
      await readPendingContinue(f.durable, f.scope),
      isA<NoPendingContinue>(),
    );
  });

  test('a_new_device_record_is_nothing_pending', () async {
    final f = await fixtureForTest();
    await f.registerNewDevice();
    f.rewrite((json) => json['state'] = 'pending');

    expect(
      await readPendingContinue(f.durable, f.scope),
      isA<NoPendingContinue>(),
    );
  });

  test('a_finished_new_device_record_is_nothing_pending', () async {
    final f = await fixtureForTest();
    await f.registerNewDevice();

    expect(
      await readPendingContinue(f.durable, f.scope),
      isA<NoPendingContinue>(),
    );
  });

  test(
    'a_record_that_cannot_be_trusted_is_unreadable_and_left_alone',
    () async {
      final f = await fixtureForTest();
      await f.prepareContinue(f.folder('Anna'));
      f.rewrite((json) => json['continueFolderName'] = 'Somebody else');
      final before = f.record;

      expect(
        await readPendingContinue(f.durable, f.scope),
        isA<PendingContinueUnreadable>(),
      );
      expect(f.record, before);
    },
  );

  test('bytes_that_are_not_a_record_are_unreadable_and_left_alone', () async {
    final f = await fixtureForTest();
    await f.prepareContinue(f.folder('Anna'));
    f.setupFile.writeAsStringSync('not json');

    expect(
      await readPendingContinue(f.durable, f.scope),
      isA<PendingContinueUnreadable>(),
    );
    expect(f.record, 'not json');
  });

  test('a_record_of_another_account_is_unreadable', () async {
    final f = await fixtureForTest();
    await f.prepareContinue(f.folder('Anna'));

    final read = await readPendingContinue(
      f.durable,
      AccountScope(server: f.scope.server, account: 'another-account'),
    );

    expect(read, isA<PendingContinueUnreadable>());
  });

  test('a_link_in_place_of_the_record_is_unreadable', () async {
    final f = await fixtureForTest();
    await f.prepareContinue(f.folder('Anna'));
    final target = File('${f.dir.path}/elsewhere.json')
      ..writeAsStringSync(f.record);
    f.setupFile.deleteSync();
    Link(f.setupFile.path).createSync(target.path);

    expect(
      await readPendingContinue(f.durable, f.scope),
      isA<PendingContinueUnreadable>(),
    );
  });
}
