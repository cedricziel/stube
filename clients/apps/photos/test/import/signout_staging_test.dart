import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/account_scope.dart';
import 'package:photos/import/staging_area.dart';

import 'cancel_support.dart';
import 'staging_support.dart' as staging;
import 'support.dart';

// A sign-out removes everything this account staged, whether or not the app
// has a row for it, and leaves every other account and server alone.
void main() {
  late Rig r;

  setUp(() async {
    r = await Rig.open();
  });
  tearDown(() async {
    await r.dispose();
    r.stagingWorld.dispose();
  });

  const otherServer = AccountScope(
    server: 'https://away.example',
    account: 'ada',
  );

  Directory plain(StagingArea area, String name, {String file = 'x.bin'}) {
    final dir = Directory('${area.accountDirectory.path}/$name')
      ..createSync(recursive: true);
    File('${dir.path}/$file').writeAsStringSync('bytes');
    return dir;
  }

  // Makes [dir] impossible to empty (a read-only directory with a file in it)
  // and back; the disk refuses the delete the way a busy volume would.
  Future<void> lock(Directory dir) async {
    Directory('${dir.path}/inner').createSync();
    File('${dir.path}/inner/f').writeAsStringSync('x');
    await Process.run('chmod', ['555', '${dir.path}/inner']);
  }

  Future<void> unlock(Directory dir) =>
      Process.run('chmod', ['755', '${dir.path}/inner']);

  // The staged entries of the account as the disk shows them.
  List<String> entries(StagingArea area) => area.accountDirectory.existsSync()
      ? [
          for (final e in area.accountDirectory.listSync(followLinks: false))
            e.uri.pathSegments.where((s) => s.isNotEmpty).last,
        ]
      : const [];

  group('staging that has no row', () {
    test('every_unadopted_phase_and_a_bare_directory_is_removed', () async {
      await staging.stage(r.area, 'unconfirmed', ['u-file']);
      await staging.stage(r.area, 'confirmed', ['c-file']);
      await (await r.area.batch('confirmed'))!.confirm(householdId: 'h1');
      await staging.stage(r.area, 'adopted', ['a-file']);
      final adopted = (await r.area.batch('adopted'))!;
      await adopted.confirm(householdId: 'h1');
      await adopted.markAdopted();
      await staging.stage(r.area, 'parked', ['p-file'], waiting: ['w']);
      await r.area.beginBatch('leased'); // a copy in progress, lease held
      plain(r.area, 'bare');
      Directory('${r.area.accountDirectory.path}/nomanifest').createSync();
      expect(entries(r.area), hasLength(7));

      final report = await r.cancellation.signOut();

      expect(entries(r.area), isEmpty);
      expect(report.unadoptedCleared, 7);
      expect(report.unadoptedKept, 0);
      expect(report.clean, isTrue);
    });

    test('a_batch_with_a_row_and_one_without_are_both_removed', () async {
      await r.shareBatch('b1');
      await staging.stage(r.area, 'orphan', ['o-file']);

      final report = await r.cancellation.signOut();

      expect(await r.queue.batches(), isEmpty);
      expect(entries(r.area), isEmpty);
      expect(report.batchesCleared, 1);
      expect(report.unadoptedCleared, 1);
    });

    test('another_account_and_another_server_are_untouched', () async {
      final other = r.stagingWorld.area(grace);
      final away = r.stagingWorld.area(otherServer);
      await staging.stage(other, 'g1', ['g-file']);
      await staging.stage(away, 'a1', ['a-file']);
      await staging.stage(r.area, 'mine', ['m-file']);

      await r.cancellation.signOut();

      expect(entries(r.area), isEmpty);
      expect(await other.batch('g1'), isNotNull);
      expect(await away.batch('a1'), isNotNull);
      expect(
        File('${other.accountDirectory.path}/g1/g-file').existsSync(),
        isTrue,
      );
    });
  });

  group('links are never followed', () {
    late Directory outside;
    late File sentinel;

    setUp(() {
      outside = Directory.systemTemp.createTempSync('stube-outside-');
      sentinel = File('${outside.path}/sentinel')..writeAsStringSync('keep');
      Directory('${outside.path}/deep').createSync();
      File('${outside.path}/deep/more').writeAsStringSync('keep');
    });
    tearDown(() => outside.deleteSync(recursive: true));

    void expectOutsideIntact() {
      expect(sentinel.readAsStringSync(), 'keep');
      expect(File('${outside.path}/deep/more').readAsStringSync(), 'keep');
    }

    test('a_linked_batch_directory_is_removed_as_a_link_only', () async {
      plain(r.area, 'real');
      Link('${r.area.accountDirectory.path}/evil').createSync(outside.path);
      Link('${r.area.accountDirectory.path}/evil-file')
          .createSync(sentinel.path);

      final report = await r.cancellation.signOut();

      expectOutsideIntact();
      expect(entries(r.area), isEmpty, reason: 'the links go, as links');
      expect(report.unadoptedKept, 0);
    });

    test('a_link_inside_a_batch_directory_is_not_entered', () async {
      final dir = plain(r.area, 'real');
      Link('${dir.path}/out').createSync(outside.path);
      Link('${dir.path}/out-file').createSync(sentinel.path);

      await r.cancellation.signOut();

      expectOutsideIntact();
      expect(entries(r.area), isEmpty);
    });

    test('a_link_in_place_of_the_account_directory_is_not_followed', () async {
      final real = r.area.accountDirectory;
      plain(r.area, 'mine');
      real.deleteSync(recursive: true);
      Link(real.path).createSync(outside.path);

      final report = await r.cancellation.signOut();

      expectOutsideIntact();
      expect(report.unadoptedKept, greaterThan(0), reason: 'refused, kept');
      expect(report.clean, isFalse);
      expect(
        Link(real.path).existsSync(),
        isTrue,
        reason: 'not removed either',
      );
    });

    test('a_link_in_place_of_the_server_directory_is_not_followed', () async {
      final server = r.area.accountDirectory.parent;
      plain(r.area, 'mine');
      server.deleteSync(recursive: true);
      Directory(
        '${outside.path}/${r.area.accountDirectory.uri.pathSegments.where((s) => s.isNotEmpty).last}',
      ).createSync();
      File(
        '${outside.path}/${r.area.accountDirectory.uri.pathSegments.where((s) => s.isNotEmpty).last}/sentinel2',
      ).writeAsStringSync('keep');
      Link(server.path).createSync(outside.path);

      final report = await r.cancellation.signOut();

      expectOutsideIntact();
      expect(
        File(
          '${outside.path}/${r.area.accountDirectory.uri.pathSegments.where((s) => s.isNotEmpty).last}/sentinel2',
        ).readAsStringSync(),
        'keep',
      );
      expect(report.clean, isFalse);
    });
  });

  group('a failed cleanup can be run again', () {
    test('an_entry_that_cannot_be_deleted_is_kept_and_found_again', () async {
      final stubborn = plain(r.area, 'stubborn');
      plain(r.area, 'easy');
      await lock(stubborn);

      final first = await r.cancellation.signOut();

      expect(first.unadoptedKept, 1);
      expect(first.unadoptedCleared, 1, reason: 'the others went on');
      expect(entries(r.area), ['stubborn']);
      expect(first.clean, isFalse);

      await unlock(stubborn);
      final second = await r.cancellation.signOut();

      expect(entries(r.area), isEmpty);
      expect(second.unadoptedKept, 0);
      expect(second.clean, isTrue);
    });

    test('a_row_whose_staging_stays_is_kept_for_the_retry', () async {
      await r.shareBatch('b1');
      await r.addItem('i1', 'b1', 'uploading');
      await lock(Directory('${r.area.accountDirectory.path}/b1'));

      // The real delete of the batch directory fails; its row must stay.
      final first = await r.cancellation.signOut();

      expect(first.batchesKept, 1);
      expect(first.batchesCleared, 0);
      expect([for (final b in await r.queue.batches()) b.state], ['cancelled']);
      expect(await r.queue.items('b1'), isNotEmpty);

      await unlock(Directory('${r.area.accountDirectory.path}/b1'));
      final second = await r.cancellation.signOut();

      expect(second.batchesCleared, 1);
      expect(await r.queue.batches(), isEmpty);
      expect(entries(r.area), isEmpty);
    });

    test('a_delete_that_throws_is_counted_and_retried', () async {
      plain(r.area, 'orphan');
      r.unadoptedDeleteFails = true;

      final first = await r.cancellation.signOut();

      expect(first.unadoptedKept, 1);
      expect(entries(r.area), ['orphan']);

      r.unadoptedDeleteFails = false;
      final second = await r.cancellation.signOut();

      expect(second.unadoptedKept, 0);
      expect(entries(r.area), isEmpty);
    });
  });

  group('the three cleanups do not wait for each other', () {
    test('landing_records_go_although_the_staging_failed', () async {
      await r.shareBatch('b1');
      plain(r.area, 'orphan');
      r.stagingDeleteFails = true;
      r.unadoptedDeleteFails = true;

      final report = await r.cancellation.signOut();

      expect(report.batchesKept, 1);
      expect(report.unadoptedKept, 1);
      expect(report.landingCleared, isTrue);
      expect(await r.queue.landingFolder('h1'), isNull);
    });

    test('the_staging_goes_although_the_landing_records_failed', () async {
      await r.shareBatch('b1');
      plain(r.area, 'orphan');
      await r.queue.database.customStatement(
        'CREATE TRIGGER no_landing_delete BEFORE DELETE ON landing_folder '
        "BEGIN SELECT RAISE(ABORT, 'busy'); END",
      );

      final first = await r.cancellation.signOut();

      expect(first.landingCleared, isFalse);
      expect(first.clean, isFalse);
      expect(first.batchesCleared, 1);
      expect(first.unadoptedCleared, 1);
      expect(entries(r.area), isEmpty);
      expect(await r.queue.landingFolder('h1'), isNotNull);

      await r.queue.database.customStatement('DROP TRIGGER no_landing_delete');
      final second = await r.cancellation.signOut();

      expect(second.landingCleared, isTrue);
      expect(await r.queue.landingFolder('h1'), isNull);
    });

    test(
      'the_unadopted_staging_goes_although_a_batchs_staging_failed',
      () async {
        await r.shareBatch('b1');
        plain(r.area, 'orphan');
        r.stagingDeleteFails = true;

        final report = await r.cancellation.signOut();

        expect(report.batchesKept, 1);
        expect(report.unadoptedCleared, greaterThanOrEqualTo(1));
        expect(
          File('${r.area.accountDirectory.path}/orphan/x.bin').existsSync(),
          isFalse,
        );
      },
    );
  });
}
