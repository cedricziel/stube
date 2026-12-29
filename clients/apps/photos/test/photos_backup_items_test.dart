// One photo or video of the library is one item, in every number backup says (mobile-apps 18.1):
// a Live Photo and a RAW+JPEG pair are one, and stand as their worst part does.

import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/backup_ledger.dart';
import 'package:photos/backup/backup_status_reader.dart';
import 'package:photos/backup/ledger_upload_state_store.dart' show ItemKeyCodec;
import 'package:photos/backup_pill.dart';
import 'package:photos/photos_backup_status.dart';
import 'package:photos/photos_backup_status_controller.dart';

const _scope = AccountScope(server: 'https://home.example', account: 'ada');
const _hash =
    'af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262';

/// What each part of a library item came to: `done`, `waiting`, `failed`, `large` (too large)
/// or `sent` (delivered, not confirmed).
const _library = <String, Map<String, String>>{
  'still': {'photo': 'done'},
  'live': {'photo': 'done', 'paired_video': 'done'},
  'live-video-failed': {'photo': 'done', 'paired_video': 'failed'},
  'live-both-failed': {'photo': 'failed', 'paired_video': 'failed'},
  'live-video-large': {'photo': 'done', 'paired_video': 'large'},
  'live-waiting': {'photo': 'waiting', 'paired_video': 'waiting'},
  'live-failed-and-large': {'photo': 'failed', 'paired_video': 'large'},
  'live-sent': {'photo': 'done', 'paired_video': 'sent'},
  'live-half-sent': {'photo': 'sent', 'paired_video': 'waiting'},
  'raw': {'photo': 'done', 'alternate': 'waiting'},
  'video': {'video': 'waiting'},
};

// 3 failed (video-failed, both-failed, failed-and-large), 1 too large, 4 waiting
// (live-waiting, live-sent, live-half-sent, raw, video = 5), 2 backed up.
const _failed = 3, _large = 1, _waiting = 5, _backedUp = 2, _sent = 1;

void main() {
  late BackupLedger ledger;
  final delivered = <String>[];

  setUp(() async {
    delivered.clear();
    ledger = await BackupLedger.open(NativeDatabase.memory(), _scope);
    await ledger.registerDevice(
      id: 'd',
      owner: _scope,
      household: 'h',
      name: 'iPhone',
      createdAt: DateTime.utc(2026),
    );
    var day = 1;
    for (final MapEntry(key: id, value: parts) in _library.entries) {
      final taken = DateTime(2026, 2, day++, 12);
      await ledger.recordScan('d', [
        for (final resource in parts.keys)
          ScannedResource(
            localId: id,
            resource: resource,
            modifiedAt: taken,
            takenAt: taken,
          ),
      ]);
      for (final MapEntry(key: resource, value: state) in parts.entries) {
        final key = AssetKey(deviceId: 'd', localId: id, resource: resource);
        switch (state) {
          case 'done':
            await ledger.markHashing(key);
            await ledger.recordHash(key, blake3: _hash, size: 42);
            await ledger.markUploading(key);
            await ledger.markLinking(key);
            await ledger.markDone(
              key,
              fileId: 'stube:files:file:$id-$resource',
              fileName: '$id-$resource',
            );
          case 'failed':
            for (var i = 0; i < BackupLedger.maxAttempts; i++) {
              await ledger.markHashing(key);
              await ledger.recordFailure(key, problem: 'read-failed');
            }
          case 'large':
            await ledger.markSkipped(key, problem: 'payload-too-large');
          case 'sent':
            delivered.add('$id|$resource');
        }
      }
    }
    // Keys as the system's journal names them.
    final keys = [
      for (final name in delivered)
        ItemKeyCodec.encode(name.split('|').first, name.split('|').last),
    ];
    delivered
      ..clear()
      ..addAll(keys);
  });
  tearDown(() => ledger.close());

  Future<PhotosBackupStatus> status({bool videos = true}) async {
    final controller = PhotosBackupStatusController(
      ledger: ledger,
      deviceId: 'd',
      includeVideos: () => videos,
      sentConfirming: () =>
          ledger.sentItems('d', delivered, includeVideos: videos),
    );
    addTearDown(controller.dispose);
    await controller.refresh();
    return controller.status.value!;
  }

  test('every_number_of_one_state_is_the_same_count_of_items', () async {
    final shown = await status();
    final report = await ledger.readStatus(
      'd',
      listLimit: 0,
      includeVideos: true,
    );

    // The headings, the card and the retry button read these.
    expect(shown.failedCount, _failed);
    expect(shown.failed, hasLength(_failed));
    expect(shown.tooLargeCount, _large);
    expect(shown.tooLarge, hasLength(_large));
    expect(shown.waitingCount, _waiting + _large);
    expect(shown.stillToSend, _waiting);
    expect(shown.waiting, hasLength(_waiting));
    expect(shown.sentCount, _sent);
    // The phone report.
    expect(
      (report.done, report.failed, report.queued, report.leftOut),
      (_backedUp, _failed, _waiting, _large),
    );
    expect(report.total, _library.length);
    // The pill.
    expect(
      summarizeBackup(shown),
      const BackupSummary(BackupPillKind.failed, count: _failed),
    );
    expect(await ledger.retryFailed('d', includeVideos: true), _failed);
    final after = await status();
    expect(after.failedCount, 0);
    expect(after.waitingCount, _waiting + _large + _failed);
  });

  test('the_list_limit_counts_items_not_their_parts', () async {
    final snapshot = await ledger.readStatus(
      'd',
      listLimit: 2,
      includeVideos: true,
    );
    expect(snapshot.failedRows.map((row) => row.localId), [
      'live-failed-and-large',
      'live-both-failed',
    ]);
    expect(snapshot.failed, _failed);
  });

  test('a_live_photo_is_one_row_that_says_which_half_is_missing', () async {
    final shown = await status();
    String? reason(String day) => shown.failed
        .where((item) => item.name == 'Live Photo, 2026-02-$day')
        .single
        .reason;

    expect(
      reason('03'),
      'Your phone couldn’t read the video part. Check that it opens on your '
      'phone, then retry. The photo is on Stube.',
    );
    expect(
      reason('04'),
      'Your phone couldn’t read this Live Photo. Check that it opens on your '
      'phone, then retry.',
    );
    expect(shown.tooLarge.single.name, 'Live Photo, 2026-02-05');
    expect(
      shown.tooLarge.single.detail,
      'The photo is on Stube. The video part is too large.',
    );
    expect(
      shown.waiting.map((item) => item.name),
      contains('Photo, 2026-02-10'),
    );
  });

  test(
    'with_videos_off_an_unsent_live_photo_video_is_left_out_by_choice',
    () async {
      final shown = await status(videos: false);
      // The video-only failure and the too-large video say nothing against their photos.
      expect(shown.failedCount, 2);
      expect(shown.tooLargeCount, 0);
      // live-half-sent only waits for its photo to be confirmed now.
      expect(shown.sentCount, 1);
      // Waiting: live-waiting, live-half-sent's photo, raw, video.
      expect(shown.waitingCount, 4);

      // "Retry 2 items" sends those two, and leaves a video alone that would not be sent.
      expect(await ledger.retryFailed('d', includeVideos: false), 2);
      Future<String> video(String id) async => (await ledger.asset(
        AssetKey(deviceId: 'd', localId: id, resource: 'paired_video'),
      ))!.status;
      expect(await video('live-video-failed'), 'failed');
      expect(await video('live-both-failed'), 'failed');
      expect((await status(videos: false)).failedCount, 0);
    },
  );
}
