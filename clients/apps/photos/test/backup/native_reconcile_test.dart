// What a scheduled run does with the chunks the system holds when the person's choices changed
// since they were made: the network a chunk may use, automatic backup, and the items still wanted.

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/backup/ledger_upload_state_store.dart';
import 'package:photos/backup/native_chunk_handoff.dart';
import 'package:photos/backup/native_reconcile.dart';
import 'package:photos/backup/native_uploads.dart';
import 'package:stube_core/upload.dart';

import 'support/fake_native_uploads.dart';

const _account = 'https://home.example.org|acct';
const _url = 'https://home.example.org/api/v1/uploads/u-1';

void main() {
  late Directory dir;
  late FakeNativeUploads uploads;
  final photo = ItemKeyCodec.encode('asset-1', 'photo');
  final video = ItemKeyCodec.encode('asset-2', 'video');

  Future<NativeChunk> chunkOf(
    String item,
    NativeTransferPolicy policy, {
    int offset = 0,
  }) async {
    final id = 'c${uploads.submitted.length}';
    File('${dir.path}/$id').writeAsBytesSync(List.filled(10, 1));
    await uploads.submit(
      _account,
      policy,
      id: id,
      itemKey: item,
      file: id,
      url: _url,
      offset: offset,
      length: 10,
      headers: const {},
      authorization: 'Bearer old',
    );
    return uploads.chunks.firstWhere((c) => c.id == id);
  }

  Future<NativeReconciled> reconcile({
    bool automatic = true,
    BackupPolicy policy = const BackupPolicy(),
    bool Function(String item)? wanted,
  }) => NativeReconcile(uploads: uploads, accountKey: _account).run(
    automatic: automatic,
    policy: policy,
    wanted: (item) async => wanted?.call(item) ?? true,
  );

  setUp(() {
    dir = Directory.systemTemp.createTempSync('reconcile');
    uploads = FakeNativeUploads(dir);
  });
  tearDown(() => dir.deleteSync(recursive: true));

  const mobile = BackupPolicy(cellular: CellularUse.photosAndVideos);

  test('a_session_name_says_its_policy', () {
    expect(
      NativeTransferPolicy.ofSession('dev.stube.photos.upload.a~b.w'),
      NativeTransferPolicy.wifiOnly,
    );
    expect(
      NativeTransferPolicy.ofSession('dev.stube.photos.upload.acct.ce'),
      NativeTransferPolicy.mobileData,
    );
    expect(NativeTransferPolicy.ofSession('dev.stube.photos.upload.a.x'), null);
    expect(
      NativeTransferPolicy.ofSession('dev.stube.photos.upload.a.cc'),
      null,
    );
    expect(
      NativeTransferPolicy.mobileData.code,
      'ce',
      reason: 'the code is what the platform names the session by',
    );
  });

  test('a_chunk_made_with_mobile_data_allowed_is_not_sent_over_mobile_data_after_wifi_only', () async {
    final made = await chunkOf(photo, NativeTransferPolicy.mobileData);
    expect(made.running, isTrue);
    expect(made.session, endsWith('.ce'));

    final done = await reconcile(); // the person chose Wi-Fi only

    final now = uploads.chunks.single;
    expect(now.running, isFalse, reason: 'no task runs under the old flags');
    expect(
      NativeTransferPolicy.ofSession(now.session),
      NativeTransferPolicy.wifiOnly,
    );
    expect(done.moved, 1);
    expect(done.stillRunning, 0);
    // The next resend is made in the Wi-Fi session: nothing is ever started under the old one.
    final handoff = NativeChunkHandoff(
      uploads: uploads,
      accountKey: _account,
      server: Uri.parse('https://home.example.org'),
      accessToken: () async => 'tok',
      policy: () async => const BackupPolicy(),
    );
    await handoff(
      ChunkHandoffRequest(
        itemKey: photo,
        path: '/api/v1/uploads/u-1',
        offset: 0,
        length: 10,
        last: true,
        source: _Bytes(),
      ),
    );
    expect(uploads.chunks.single.running, isTrue);
    expect(uploads.chunks.single.session, endsWith('.w'));
    expect(uploads.resubmits, 1);
  });

  test('the_handoff_alone_never_sends_a_chunk_again_into_a_session_that_allows_more_than_the_policy', () async {
    final made = await chunkOf(photo, NativeTransferPolicy.mobileData);
    await uploads.finish(made, const NativeNetwork(-1005));
    final handoff = NativeChunkHandoff(
      uploads: uploads,
      accountKey: _account,
      server: Uri.parse('https://home.example.org'),
      accessToken: () async => 'tok',
      policy: () async => const BackupPolicy(),
    );

    await handoff(
      ChunkHandoffRequest(
        itemKey: photo,
        path: '/api/v1/uploads/u-1',
        offset: 0,
        length: 10,
        last: true,
        source: _Bytes(),
      ),
    );

    expect(uploads.chunks.single.session, endsWith('.w'));
    expect(uploads.chunks.single.running, isTrue);
    expect(uploads.moves, 1);
  });

  test('a_video_stays_on_wifi_when_only_photos_may_use_mobile_data', () async {
    final a = await chunkOf(photo, NativeTransferPolicy.wifiOnly);
    final b = await chunkOf(video, NativeTransferPolicy.mobileData);
    await uploads.finish(a, const NativeNetwork(-1));
    expect(b.running, isTrue);

    await reconcile(policy: const BackupPolicy(cellular: CellularUse.photos));

    final byItem = {for (final c in uploads.chunks) c.itemKey: c};
    expect(byItem[photo]!.session, endsWith('.ce'), reason: 'photos may now');
    expect(byItem[video]!.session, endsWith('.w'));
    expect(byItem[video]!.running, isFalse);
  });

  test('a_chunk_that_is_sending_on_a_stricter_session_is_left_alone', () async {
    await chunkOf(photo, NativeTransferPolicy.wifiOnly);

    final done = await reconcile(policy: mobile);

    expect(uploads.chunks.single.running, isTrue);
    expect(uploads.chunks.single.session, endsWith('.w'));
    expect(done.moved, 0);
  });

  test(
    'an_idle_chunk_on_a_stricter_session_moves_to_the_allowed_one',
    () async {
      final made = await chunkOf(photo, NativeTransferPolicy.wifiOnly);
      await uploads.finish(made, const NativeNetwork(-1));

      final done = await reconcile(policy: mobile);

      expect(done.moved, 1);
      expect(uploads.chunks.single.session, endsWith('.ce'));
    },
  );

  test('a_chunk_that_does_not_stop_in_time_is_counted_and_left', () async {
    await chunkOf(photo, NativeTransferPolicy.mobileData);
    uploads.quiet = false;

    final done = await reconcile();

    expect(done.stillRunning, 1);
    expect(done.moved, 0);
    expect(uploads.chunks.single.session, endsWith('.ce'));
  });

  test('a_chunk_that_cannot_move_is_dropped_so_it_is_cut_again', () async {
    final made = await chunkOf(photo, NativeTransferPolicy.mobileData);
    await uploads.finish(made, const NativeNetwork(-1));
    uploads.moveRefuses = true;

    await reconcile();

    expect(uploads.chunks, isEmpty);
    expect(dir.listSync(), isEmpty, reason: 'its file went with it');
  });

  test('automatic_backup_off_stops_everything_and_drops_it', () async {
    await chunkOf(photo, NativeTransferPolicy.wifiOnly);
    await chunkOf(video, NativeTransferPolicy.mobileData);

    await reconcile(automatic: false);

    expect(uploads.stopped, [(_account, false), (_account, true)]);
    expect(uploads.chunks, isEmpty);
    expect(dir.listSync(), isEmpty);
  });

  test('a_choice_turned_on_before_the_stop_is_not_stopped', () async {
    await chunkOf(photo, NativeTransferPolicy.wifiOnly);

    await NativeReconcile(uploads: uploads, accountKey: _account).run(
      automatic: false,
      policy: const BackupPolicy(),
      wanted: (_) async => true,
      stillWanted: () async => false,
    );

    expect(uploads.stopped, isEmpty);
    expect(uploads.chunks, hasLength(1));
  });

  test('a_choice_turned_on_after_the_stop_keeps_what_was_stopped', () async {
    await chunkOf(photo, NativeTransferPolicy.wifiOnly);
    var asks = 0;

    await NativeReconcile(uploads: uploads, accountKey: _account).run(
      automatic: false,
      policy: const BackupPolicy(),
      wanted: (_) async => true,
      stillWanted: () async => ++asks < 2,
    );

    expect(uploads.stopped, [(_account, false)]);
    expect(uploads.chunks, hasLength(1), reason: 'not dropped');
  });

  test('a_task_that_does_not_stop_when_automatic_backup_goes_off_is_counted_and_not_dropped', () async {
    await chunkOf(photo, NativeTransferPolicy.wifiOnly);
    uploads.quiet = false;

    final done = await reconcile(automatic: false);

    expect(done.stillRunning, 1);
    expect(uploads.chunks, hasLength(1), reason: 'the next try drops it');
    expect(uploads.stopped, [(_account, false)]);

    uploads.quiet = true;
    final again = await reconcile(automatic: false);

    expect(again.stillRunning, 0);
    expect(uploads.chunks, isEmpty);
  });

  test('a_chunk_of_an_item_that_is_gone_from_the_ledger_is_dropped', () async {
    await chunkOf(photo, NativeTransferPolicy.wifiOnly);
    await chunkOf(video, NativeTransferPolicy.wifiOnly);

    final done = await reconcile(wanted: (item) => item == video);

    expect(uploads.chunks.map((c) => c.itemKey), [video]);
    expect(done.dropped, 1);
    expect(uploads.quiesced, [
      photo,
    ], reason: 'the one that ran was stopped first');
  });

  test(
    'orphaned_chunk_files_are_swept_first_whatever_the_switch_says',
    () async {
      await reconcile();
      await reconcile(automatic: false);

      expect(uploads.swept, 2);
    },
  );

  test(
    'a_sweep_that_fails_does_not_keep_automatic_off_from_stopping_the_uploads',
    () async {
      await chunkOf(photo, NativeTransferPolicy.wifiOnly);
      uploads.failing['sweep'] = StateError('no room');

      final done = await reconcile(automatic: false);

      expect(done.failed, isTrue, reason: 'it is reported');
      expect(uploads.stopped, [(_account, false), (_account, true)]);
      expect(uploads.chunks, isEmpty);
    },
  );

  test(
    'a_sweep_that_fails_does_not_keep_the_chunks_from_leaving_mobile_data',
    () async {
      await chunkOf(photo, NativeTransferPolicy.mobileData);
      uploads.failing['sweep'] = StateError('no room');

      final done = await reconcile();

      expect(done.failed, isTrue);
      expect(done.moved, 1);
      expect(uploads.chunks.single.session, endsWith('.w'));
    },
  );

  test(
    'one_item_that_fails_does_not_keep_the_others_off_mobile_data',
    () async {
      await chunkOf(photo, NativeTransferPolicy.mobileData);
      await chunkOf(video, NativeTransferPolicy.mobileData);
      uploads.failingFor['quiesce'] = photo;

      final done = await reconcile();

      expect(done.failed, isTrue);
      final byItem = {for (final c in uploads.chunks) c.itemKey: c};
      expect(byItem[video]!.session, endsWith('.w'));
      expect(byItem[video]!.running, isFalse);
    },
  );

  test(
    'an_item_the_ledger_cannot_answer_for_is_left_alone_and_the_rest_go_on',
    () async {
      await chunkOf(photo, NativeTransferPolicy.mobileData);
      await chunkOf(video, NativeTransferPolicy.mobileData);

      final done = await NativeReconcile(uploads: uploads, accountKey: _account)
          .run(
            automatic: true,
            policy: const BackupPolicy(),
            wanted: (item) async {
              if (item == photo) throw StateError('ledger busy');
              return true;
            },
          );

      expect(done.failed, isTrue);
      final byItem = {for (final c in uploads.chunks) c.itemKey: c};
      expect(byItem[video]!.session, endsWith('.w'));
      expect(
        byItem[photo]!.session,
        endsWith('.w'),
        reason: 'still moved by policy',
      );
    },
  );

  group('what the start could not put in order', () {
    test('a_chunk_that_does_not_stop_holds_its_item', () async {
      await chunkOf(photo, NativeTransferPolicy.mobileData);
      uploads.quiet = false;

      final done = await reconcile();

      expect(done.held, {photo});
      expect(done.stillRunning, 1);
      expect(done.journalUnreadable, isFalse);
    });

    test('a_move_that_fails_holds_its_item_and_not_the_others', () async {
      await chunkOf(photo, NativeTransferPolicy.mobileData);
      await chunkOf(video, NativeTransferPolicy.wifiOnly);
      uploads.failing['move'] = StateError('move');

      final done = await reconcile();

      expect(done.held, {photo});
      expect(done.failed, isTrue);
    });

    test('an_item_the_ledger_cannot_answer_for_is_held', () async {
      await chunkOf(photo, NativeTransferPolicy.wifiOnly);

      final done = await NativeReconcile(uploads: uploads, accountKey: _account)
          .run(
            automatic: true,
            policy: const BackupPolicy(),
            wanted: (_) async => throw StateError('ledger'),
          );

      expect(done.held, {photo});
      expect(uploads.chunks, hasLength(1), reason: 'left as it is');
    });

    test('an_unreadable_journal_is_said_so_and_names_no_item', () async {
      await chunkOf(photo, NativeTransferPolicy.wifiOnly);
      uploads.failing['list'] = StateError('journal');

      final done = await reconcile();

      expect(done.journalUnreadable, isTrue);
      expect(done.held, isEmpty);
    });

    test('a_chunk_that_starts_running_after_the_list_is_not_dropped_when_it_cannot_move', () async {
      final made = await chunkOf(photo, NativeTransferPolicy.mobileData);
      await uploads.finish(made, const NativeNetwork(-1005));
      uploads.moveRefuses = true;
      uploads.afterList = () {
        uploads.start(made);
        uploads.afterList = null;
      };

      final done = await reconcile();

      expect(done.dropped, 0);
      expect(done.stillRunning, 1);
      expect(done.held, {photo});
      expect(
        uploads.chunks.single.id,
        made.id,
        reason: 'its task keeps its chunk',
      );
      expect(File('${dir.path}/${made.id}').existsSync(), isTrue);
    });

    test(
      'a_dropped_item_whose_task_starts_after_the_list_keeps_its_chunk',
      () async {
        final made = await chunkOf(photo, NativeTransferPolicy.wifiOnly);
        await uploads.finish(made, const NativeNetwork(-1005));
        uploads.afterList = () {
          uploads.start(made);
          uploads.afterList = null;
        };

        final done = await reconcile(wanted: (_) => false);

        expect(done.dropped, 0);
        expect(done.stillRunning, 1);
        expect(uploads.chunks, hasLength(1));
      },
    );

    test(
      'one_acknowledge_that_fails_does_not_keep_the_others_from_being_dropped',
      () async {
        final one = await chunkOf(photo, NativeTransferPolicy.wifiOnly);
        await chunkOf(photo, NativeTransferPolicy.wifiOnly);
        uploads.failingAcknowledge.add(one.id);

        final done = await reconcile(wanted: (_) => false);

        expect(done.dropped, 1);
        expect(done.failed, isTrue);
        expect(uploads.chunks.map((c) => c.id), [one.id]);
      },
    );
  });

  test('a_channel_that_fails_ends_the_reconcile_and_throws_nothing', () async {
    await chunkOf(photo, NativeTransferPolicy.mobileData);
    uploads.failing['list'] = StateError('no channel');

    final done = await reconcile();

    expect(done.failed, isTrue);
  });
}

final class _Bytes implements UploadSource {
  @override
  Stream<List<int>> open(int offset, int length) =>
      Stream.value(List.filled(length, 2));
}
