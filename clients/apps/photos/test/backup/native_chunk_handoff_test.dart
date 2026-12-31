// What the handoff of a scheduled run does with the system's journal: which chunk is cut, sent
// again, kept or dropped for the offset the server reports now, and what it refuses to do.

import 'dart:async';
import 'dart:io';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/account_scope.dart';
import 'package:photos/backup/automatic_backup.dart';
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/backup/ledger_upload_state_store.dart';
import 'package:photos/backup/native_chunk_handoff.dart';
import 'package:photos/backup/native_resends.dart';
import 'package:photos/backup/native_uploads.dart';
import 'package:stube_core/upload.dart';

import 'support/fake_native_uploads.dart';

/// [size] bytes whose value is the offset modulo 251, and a record of what was opened.
final class _Source implements UploadSource {
  _Source(this.size, {this.short = 0, this.broken = false, this.onRead});

  final int size;
  final int short;
  final bool broken;
  final void Function()? onRead;

  @override
  Stream<List<int>> open(int offset, int length) async* {
    onRead?.call();
    if (broken) throw const FileSystemException('gone');
    final end = offset + length - short;
    for (var at = offset; at < end; at += 65536) {
      final count = end - at < 65536 ? end - at : 65536;
      yield Uint8List.fromList([
        for (var i = 0; i < count; i++) (at + i) % 251,
      ]);
    }
  }
}

void main() {
  late Directory dir;
  late FakeNativeUploads uploads;
  var token = 'tok-1';
  String? tokenNow() => token.isEmpty ? null : token;
  var policy = const BackupPolicy();

  final photo = ItemKeyCodec.encode('asset-1', 'photo');
  final video = ItemKeyCodec.encode('asset-2', 'video');

  NativeChunkHandoff handoff() => NativeChunkHandoff(
    uploads: uploads,
    accountKey: 'https://home.example.org|acct',
    server: Uri.parse('https://home.example.org'),
    accessToken: () async => tokenNow(),
    policy: () async => policy,
  );

  ChunkHandoffRequest request({
    String? item,
    int offset = 0,
    int length = 100,
    bool last = false,
    UploadSource? source,
  }) => ChunkHandoffRequest(
    itemKey: item ?? photo,
    path: '/api/v1/uploads/u-1',
    offset: offset,
    length: length,
    last: last,
    source: source ?? _Source(1 << 30),
  );

  Future<UploadFailureKind> run(ChunkHandoffRequest r) async =>
      (await handoff().call(r)).kind;

  List<String> files() => dir.listSync().map((f) => f.path).toList();

  setUp(() {
    dir = Directory.systemTemp.createTempSync('handoff');
    uploads = FakeNativeUploads(dir);
    token = 'tok-1';
    policy = const BackupPolicy();
  });
  tearDown(() => dir.deleteSync(recursive: true));

  test(
    'a_new_chunk_is_cut_from_the_offset_and_handed_over_with_its_headers',
    () async {
      final kind = await run(request(offset: 10, length: 100));

      expect(kind, UploadFailureKind.handedOver);
      final chunk = uploads.submitted.single;
      expect(chunk.offset, 10);
      expect(chunk.length, 100);
      expect(chunk.itemKey, photo);
      final bytes = File('${dir.path}/${chunk.file}').readAsBytesSync();
      expect(bytes, [for (var i = 10; i < 110; i++) i % 251]);
      expect(uploads.authorizations, ['Bearer tok-1']);
    },
  );

  test('the_chunk_says_where_it_goes_and_whether_it_is_the_last', () async {
    await run(request(offset: 5, length: 20, last: true));

    final entry = uploads.chunks.single;
    expect(entry.offset, 5);
    // The platform got the headers and the address through submit; the fake keeps them.
    expect(uploads.lastHeaders, {
      'Upload-Offset': '5',
      'Upload-Complete': '?1',
      'Content-Type': 'application/partial-upload',
    });
    expect(uploads.lastUrl, 'https://home.example.org/api/v1/uploads/u-1');
  });

  test('a_chunk_that_still_runs_is_left_alone', () async {
    await run(request());
    final before = uploads.submitted.length;

    final kind = await run(request());

    expect(kind, UploadFailureKind.handedOver);
    expect(uploads.submitted, hasLength(before));
    expect(uploads.resubmits, 0);
    expect(files(), hasLength(1));
  });

  test('a_chunk_the_connection_cut_is_sent_again_with_a_fresh_token', () async {
    await run(request());
    await uploads.finish(uploads.chunks.single, const NativeNetwork(-1005));
    token = 'tok-2';

    final kind = await run(request());

    expect(kind, UploadFailureKind.handedOver);
    expect(uploads.resubmits, 1);
    expect(uploads.submitted, hasLength(1), reason: 'no second chunk is cut');
    expect(uploads.authorizations.last, 'Bearer tok-2');
  });

  for (final result in <NativeChunkResult>[
    const NativeAuthStale(),
    const NativeRetryLater(503, null),
    const NativeCancelled(),
    const NativeAccepted(null),
  ]) {
    test(
      'a_${result.runtimeType}_chunk_at_the_servers_offset_is_sent_again',
      () async {
        await run(request());
        await uploads.finish(uploads.chunks.single, result);

        await run(request());

        expect(uploads.resubmits, 1);
        expect(uploads.submitted, hasLength(1));
      },
    );
  }

  test('a_chunk_nobody_ever_heard_back_from_is_sent_again_when_it_starts_where_the_server_stands', () async {
    await run(request());
    uploads.forgetResult(uploads.chunks.single);

    await run(request());

    expect(uploads.resubmits, 1);
  });

  test('a_chunk_the_server_took_is_dropped_and_the_next_is_cut', () async {
    await run(request(offset: 0, length: 100));
    await uploads.finish(uploads.chunks.single, const NativeAccepted(100));

    final kind = await run(request(offset: 100, length: 50, last: true));

    expect(kind, UploadFailureKind.handedOver);
    expect(uploads.acknowledged, 1);
    expect(uploads.chunks.single.offset, 100);
    expect(uploads.chunks.single.length, 50);
    expect(files(), hasLength(1), reason: 'the old chunk file is gone');
  });

  test(
    'a_chunk_that_starts_elsewhere_than_the_server_stands_is_never_sent_again',
    () async {
      await run(request(offset: 0, length: 100));
      await uploads.finish(uploads.chunks.single, const NativeNetwork(-1001));

      await run(request(offset: 40, length: 100));

      expect(uploads.resubmits, 0);
      expect(uploads.acknowledged, 1);
      expect(uploads.chunks.single.offset, 40);
    },
  );

  test(
    'a_long_chunk_that_failed_on_the_network_twice_is_cut_again_at_8_mib',
    () async {
      const long = 32 << 20;
      await run(request(length: long));
      await uploads.finish(uploads.chunks.single, const NativeNetwork(-1005));
      await run(request(length: long));
      expect(
        uploads.resubmits,
        1,
        reason: 'the first failure is sent again as it is',
      );
      await uploads.finish(uploads.chunks.single, const NativeNetwork(-1005));

      await run(request(length: long, last: true));

      expect(uploads.resubmits, 1);
      expect(uploads.acknowledged, 1);
      final cut = uploads.chunks.single;
      expect(cut.length, smallChunkBytes);
      expect(File('${dir.path}/${cut.file}').lengthSync(), smallChunkBytes);
      expect(
        uploads.lastHeaders['Upload-Complete'],
        '?0',
        reason: 'the cut stops short of the end',
      );
    },
  );

  test('a_short_chunk_is_not_cut_down_whatever_it_failed_on', () async {
    for (var i = 0; i < 3; i++) {
      await run(request(length: smallChunkBytes));
      await uploads.finish(uploads.chunks.single, const NativeNetwork(-1005));
    }

    await run(request(length: smallChunkBytes));

    expect(uploads.acknowledged, 0);
    expect(uploads.resubmits, 3);
  });

  test('the_cut_down_chunk_is_the_last_when_it_reaches_the_end', () async {
    await run(request(length: smallChunkBytes + 1, last: true));
    await uploads.finish(uploads.chunks.single, const NativeNetwork(-1005));
    await run(request(length: smallChunkBytes + 1, last: true));
    await uploads.finish(uploads.chunks.single, const NativeNetwork(-1005));

    await run(request(length: smallChunkBytes + 1, last: true));

    expect(uploads.chunks.single.length, smallChunkBytes);
    expect(uploads.lastHeaders['Upload-Complete'], '?0');
  });

  test('a_refusal_for_good_is_dropped_and_ends_the_item_as_refused', () async {
    await run(request());
    await uploads.finish(uploads.chunks.single, const NativeRefused(400));

    final kind = await run(request());

    expect(kind, UploadFailureKind.contractViolation);
    expect(uploads.chunks, isEmpty);
    expect(files(), isEmpty);
  });

  test('a_refusal_names_what_it_means', () async {
    final kinds = <int, UploadFailureKind>{};
    for (final status in [403, 413, 404, 418]) {
      uploads.wipe();
      await run(request());
      await uploads.finish(uploads.chunks.single, NativeRefused(status));
      kinds[status] = await run(request());
    }
    expect(kinds, {
      403: UploadFailureKind.forbidden,
      413: UploadFailureKind.payloadTooLarge,
      404: UploadFailureKind.uploadGone,
      418: UploadFailureKind.contractViolation,
    });
  });

  for (final status in [409, 412, 416]) {
    test(
      'a_${status}_means_out_of_step_and_the_next_chunk_is_cut_from_the_offset_head_reported',
      () async {
        await run(request(offset: 0));
        await uploads.finish(uploads.chunks.single, NativeRefused(status));

        final kind = await run(request(offset: 0));

        expect(kind, UploadFailureKind.handedOver);
        expect(uploads.acknowledged, 1);
        expect(uploads.chunks.single.offset, 0);
        expect(uploads.submitted, hasLength(2), reason: 'a new chunk was cut');
      },
    );
  }

  test('a_413_on_a_long_chunk_is_a_proxys_body_limit_and_the_chunk_is_cut_again_at_8_mib', () async {
    final h = handoff();
    await h.call(request(length: 32 << 20));
    await uploads.finish(uploads.chunks.single, const NativeRefused(413));

    final answer = await h.call(request(length: 32 << 20));

    expect(answer.kind, UploadFailureKind.handedOver);
    expect(uploads.chunks.single.length, smallChunkBytes);
    // The run remembers it: the next chunk of any item is cut small at once.
    await uploads.finish(uploads.chunks.single, const NativeAccepted(null));
    await h.call(request(offset: smallChunkBytes, length: 32 << 20));
    expect(uploads.chunks.last.length, smallChunkBytes);
    await h.call(request(item: video, length: 32 << 20));
    expect(uploads.chunks.last.length, smallChunkBytes);
  });

  test('a_413_on_a_chunk_of_8_mib_or_less_is_reported_as_too_large', () async {
    await run(request(length: smallChunkBytes));
    await uploads.finish(uploads.chunks.single, const NativeRefused(413));

    expect(
      await run(request(length: smallChunkBytes)),
      UploadFailureKind.payloadTooLarge,
    );
  });

  ChunkHandoffRequest newUpload() => ChunkHandoffRequest(
    itemKey: photo,
    path: '/api/v1/uploads/u-2',
    offset: 0,
    length: 100,
    last: false,
    source: _Source(1 << 30),
  );

  test('a_chunk_of_another_upload_is_never_the_current_one', () async {
    await run(request());
    await uploads.finish(uploads.chunks.single, const NativeNetwork(-1005));

    final kind = (await handoff().call(newUpload())).kind;

    expect(kind, UploadFailureKind.handedOver);
    expect(
      uploads.resubmits,
      0,
      reason: 'the old address is not sent to again',
    );
    expect(uploads.acknowledged, 1);
    expect(uploads.chunks.single.url, endsWith('/u-2'));
  });

  test('a_running_chunk_of_another_upload_is_stopped_and_does_not_count_as_under_way', () async {
    await run(request());

    await handoff().call(newUpload());

    expect(uploads.quiesced, [photo]);
    expect(uploads.chunks.single.url, endsWith('/u-2'));
    expect(uploads.chunks.single.running, isTrue);
  });

  test(
    'a_running_chunk_of_another_upload_that_does_not_stop_is_left_alone',
    () async {
      await run(request());
      uploads.quiet = false;

      await handoff().call(newUpload());

      expect(
        uploads.submitted,
        hasLength(1),
        reason: 'nothing is written to the new upload yet',
      );
    },
  );

  test('a_phone_without_room_for_the_chunk_file_leaves_the_item_alone_and_stops_the_handing_over', () async {
    uploads.directoryOverride = '${dir.path}/missing/folder';

    final answer = await handoff().call(request());

    expect(answer.kind, UploadFailureKind.handedOver);
    expect((answer as UploadFailed).handoffFull, isTrue);
    expect(answer.handoffStop, 'waiting-for-space');
    expect(uploads.submitted, isEmpty);
  });

  test('a_source_that_cannot_be_read_is_not_a_phone_without_room', () async {
    final answer = await handoff().call(
      request(source: _Source(1 << 30, broken: true)),
    );

    expect(answer.kind, UploadFailureKind.sourceUnreadable);
  });

  test(
    'a_server_that_asked_to_wait_is_not_asked_again_before_it_has_passed',
    () async {
      var now = DateTime.utc(2026, 4, 1, 12);
      uploads.clock = () => now;
      NativeChunkHandoff at() => NativeChunkHandoff(
        uploads: uploads,
        accountKey: 'k',
        server: Uri.parse('https://home.example.org'),
        accessToken: () async => 'tok',
        policy: () async => policy,
        clock: () => now,
      );
      await at().call(request());
      await uploads.finish(
        uploads.chunks.single,
        const NativeRetryLater(429, 30),
      );

      now = now.add(const Duration(seconds: 10));
      final early = await at().call(request());

      expect(early, isA<UploadServerFailure>());
      expect(
        (early as UploadServerFailure).retryAfter,
        const Duration(seconds: 20),
      );
      expect(uploads.resubmits, 0);

      now = now.add(const Duration(seconds: 25));
      final later = await at().call(request());

      expect(later.kind, UploadFailureKind.handedOver);
      expect(uploads.resubmits, 1);
    },
  );

  test('a_507_is_a_full_store_and_the_chunk_is_dropped', () async {
    await run(request());
    await uploads.finish(
      uploads.chunks.single,
      const NativeRetryLater(507, null),
    );

    final answer = await handoff().call(request());

    expect(answer, isA<UploadServerFailure>());
    expect((answer as UploadServerFailure).status, 507);
    expect(uploads.chunks, isEmpty);
  });

  test('a_chunk_that_never_moves_the_offset_is_cut_down_and_then_the_item_counts_a_failed_attempt', () async {
    final h = handoff();
    await h.call(request(length: 32 << 20));
    UploadFailureKind? ended;
    var rounds = 0;
    while (ended == null && rounds++ < 20) {
      // A hotel's login page: every send is answered 200 and the offset stays.
      await uploads.finish(uploads.chunks.single, const NativeAccepted(null));
      final answer = await h.call(request(length: 32 << 20));
      if (answer.kind != UploadFailureKind.handedOver) ended = answer.kind;
    }

    expect(ended, UploadFailureKind.stalled);
    expect(uploads.chunks, isEmpty);
    expect(
      uploads.submitted.any((c) => c.length == smallChunkBytes),
      isTrue,
      reason: 'it dropped to 8 MiB first',
    );
    expect(uploads.resubmits, lessThanOrEqualTo(maxChunkAttempts));
  });

  test(
    'an_error_of_the_channel_ends_the_work_without_a_wait_and_leaves_no_file',
    () async {
      for (final method in ['list', 'directory', 'submit']) {
        uploads.wipe();
        uploads.failing
          ..clear()
          ..[method] = StateError('channel');

        final answer = await handoff().call(request());

        expect(answer.kind, UploadFailureKind.handedOver, reason: method);
        expect((answer as UploadFailed).handoffStop, 'error', reason: method);
        expect(answer.handoffFull, isTrue, reason: method);
        expect(files(), isEmpty, reason: method);
      }
    },
  );

  test('the_system_being_full_is_remembered_for_the_run', () async {
    final small = FakeNativeUploads(dir, maxChunks: 1);
    final h = NativeChunkHandoff(
      uploads: small,
      accountKey: 'k',
      server: Uri.parse('https://home.example.org'),
      accessToken: () async => 'tok',
      policy: () async => policy,
    );
    await h.call(request());
    final second = await h.call(request(item: video));
    expect((second as UploadFailed).handoffFull, isTrue);
    expect(h.full, isTrue);
    final cut = small.submitted.length;

    final third = await h.call(
      request(item: ItemKeyCodec.encode('asset-9', 'photo')),
    );

    expect((third as UploadFailed).handoffFull, isTrue);
    expect(
      small.submitted,
      hasLength(cut),
      reason: 'nothing was cut or submitted for it',
    );
    expect(files(), hasLength(1));
  });

  test(
    'a_full_account_takes_the_chunk_as_handed_over_and_leaves_no_file',
    () async {
      final small = FakeNativeUploads(dir, maxChunks: 1);
      final h = NativeChunkHandoff(
        uploads: small,
        accountKey: 'k',
        server: Uri.parse('https://home.example.org'),
        accessToken: () async => 'tok',
        policy: () async => policy,
      );
      await h.call(request(item: photo));

      final answer = await h.call(
        request(item: ItemKeyCodec.encode('asset-3', 'photo')),
      );

      expect(answer.kind, UploadFailureKind.handedOver);
      expect(small.chunks, hasLength(1));
      expect(
        files(),
        hasLength(1),
        reason: 'the platform deleted the second file',
      );
    },
  );

  test('a_long_video_goes_on_chunk_by_chunk_when_the_byte_limit_is_reached_by_newer_photos', () async {
    final limited = FakeNativeUploads(dir, maxChunks: 40, maxBytes: 250);
    final h = NativeChunkHandoff(
      uploads: limited,
      accountKey: 'k',
      server: Uri.parse('https://home.example.org'),
      accessToken: () async => 'tok',
      policy: () async => policy,
    );
    // The video has a finished chunk waiting in the journal.
    await h.call(request(item: video, offset: 0));
    await limited.finish(limited.chunks.single, const NativeAccepted(null));
    // Newer photos take the rest of the room, and the system says it is full.
    final photoB = ItemKeyCodec.encode('b', 'photo');
    final photoC = ItemKeyCodec.encode('c', 'photo');
    final photoD = ItemKeyCodec.encode('d', 'photo');
    expect(
      (await h.call(request(item: photoB))).kind,
      UploadFailureKind.handedOver,
    );
    expect(
      ((await h.call(request(item: photoC))) as UploadFailed).handoffFull,
      isTrue,
    );
    expect(h.full, isTrue);
    expect(
      ((await h.call(request(item: photoD))) as UploadFailed).handoffFull,
      isTrue,
    );
    expect(
      limited.chunks.map((c) => c.itemKey),
      unorderedEquals([video, photoB]),
    );

    // The video's next requests are never turned away, offset by offset.
    for (var offset = 100; offset <= 300; offset += 100) {
      final answer = await h.call(request(item: video, offset: offset));
      expect(
        (answer as UploadFailed).handoffFull,
        isFalse,
        reason: 'offset $offset',
      );
      final chunk = limited.chunks.firstWhere((c) => c.itemKey == video);
      expect(chunk.offset, offset);
      await limited.finish(chunk, const NativeAccepted(null));
    }
    expect(limited.chunks.where((c) => c.itemKey == video), hasLength(1));
  });

  group('a chunk the server refused as unauthenticated', () {
    late NativeResends resends;
    var forced = 0;
    late DateTime until;

    // One wake of the app: what it learned of the last one is in [resends].
    NativeChunkHandoff wake() => NativeChunkHandoff(
      uploads: uploads,
      accountKey: 'https://home.example.org|acct',
      server: Uri.parse('https://home.example.org'),
      accessToken: () async => tokenNow(),
      freshToken: () async => (token: 'fresh-${++forced}', until: until),
      resends: resends,
      policy: () async => policy,
    );

    setUp(() {
      resends = NativeResends(File('${dir.path}/resends.json'));
      forced = 0;
      until = DateTime.now().add(const Duration(hours: 1));
      uploads.clock = DateTime.now;
    });

    Future<void> refuse() async {
      for (final chunk in uploads.chunks.where((c) => c.running)) {
        await uploads.finish(chunk, const NativeAuthStale());
      }
    }

    test('a_refused_fresh_chunk_stops_the_handing_over', () async {
      await wake().call(request());
      await refuse();
      await wake().call(request());
      await refuse();

      final handoff = wake();
      final answer = await handoff.call(request()) as UploadFailed;

      expect(answer.handoffStop, 'sign-in-refused');
      expect((forced, uploads.resubmits), (1, 1));
      expect(uploads.chunks, isEmpty, reason: 'nothing left to wake the app');
      final other = await handoff.call(request(item: video)) as UploadFailed;
      expect(other.handoffStop, 'sign-in-refused');
      expect(uploads.submitted, hasLength(1));

      final next = await wake().call(request()) as UploadFailed;
      expect((next.handoffStop, uploads.submitted.length), (null, 2));
    });

    test('one_wake_forces_one_refresh_for_all_its_chunks', () async {
      await wake().call(request());
      await wake().call(request(item: video));
      await refuse();

      final handoff = wake();
      await handoff.call(request());
      await handoff.call(request(item: video));

      expect((forced, uploads.resubmits), (1, 2));
      expect(uploads.authorizations.skip(2), everyElement('Bearer fresh-1'));
    });

    test('a_fresh_token_that_expired_in_the_queue_is_not_a_refusal', () async {
      until = DateTime.now().subtract(const Duration(seconds: 1));
      await wake().call(request());
      await refuse();
      await wake().call(request());
      await refuse();

      final answer = await wake().call(request()) as UploadFailed;

      expect((answer.handoffStop, uploads.resubmits), (null, 2));
    });

    test('refused_sends_do_not_stall_an_upload', () async {
      until = DateTime.now().subtract(const Duration(seconds: 1));
      await wake().call(request());
      for (var i = 0; i < maxChunkAttempts + 2; i++) {
        await refuse();
        await wake().call(request());
      }
      await uploads.finish(uploads.chunks.single, const NativeNetwork(-1005));

      final kind = await wake().call(request());

      expect(kind.kind, UploadFailureKind.handedOver);
      expect(uploads.chunks.single.running, isTrue);
    });
  });

  group('a run in motion', () {
    NativeChunkHandoff live({
      Future<bool> Function()? automatic,
      Future<bool> Function()? signedOut,
      Future<String?> Function()? accessToken,
      Future<BackupPolicy?> Function()? saved,
      Set<String> held = const {},
    }) => NativeChunkHandoff(
      uploads: uploads,
      accountKey: 'https://home.example.org|acct',
      server: Uri.parse('https://home.example.org'),
      accessToken: accessToken ?? () async => tokenNow(),
      policy: saved ?? () async => policy,
      automatic: automatic ?? () async => true,
      signedOut: signedOut ?? () async => true,
      held: held,
    );

    group('a setting turned while the chunk is being handed over', () {
      late AutomaticBackupSwitch switchFile;
      late AutomaticBackupControl control;
      const key = 'https://home.example.org|acct';

      late Directory durable;
      tearDown(() => durable.deleteSync(recursive: true));

      setUp(() async {
        durable = Directory.systemTemp.createTempSync('durable');
        switchFile = AutomaticBackupSwitch(
          durable,
          const AccountScope(
            server: 'https://home.example.org',
            account: 'ada',
          ),
        );
        await switchFile.write(on: true);
        control = AutomaticBackupControl(
          switchFile: switchFile,
          uploads: uploads,
          accountKey: key,
          policy: () async => policy,
          wanted: (_) async => true,
        );
      });

      NativeChunkHandoff watching({Future<BackupPolicy?> Function()? saved}) =>
          live(automatic: switchFile.isOn, saved: saved);

      test('backup_turned_off_between_the_switch_read_and_the_policy_read_leaves_no_chunk', () async {
        final hold = Completer<void>();
        var reads = 0;
        final h = watching(
          saved: () async {
            // The first read starts the call; the second is the last look before the submit.
            if (++reads == 2) await hold.future;
            return policy;
          },
        );

        final pending = h.call(request());
        while (reads < 2) {
          await Future<void>.delayed(Duration.zero);
        }
        await control.setAutomatic(on: false);
        expect(uploads.chunks, isEmpty, reason: 'nothing to drop yet');
        hold.complete();
        final answer = await pending;

        expect((answer as UploadFailed).handoffStop, 'automatic-off');
        expect(uploads.chunks, isEmpty, reason: 'the chunk did not stay');
        expect(files(), isEmpty);
      });

      test('backup_turned_off_at_the_submit_itself_leaves_no_chunk', () async {
        uploads.beforeSubmit = () => control.setAutomatic(on: false);

        final answer = await watching().call(request());

        expect((answer as UploadFailed).handoffStop, 'automatic-off');
        expect(uploads.chunks, isEmpty);
        expect(files(), isEmpty);
      });

      test('backup_turned_off_while_a_resubmit_goes_leaves_no_chunk', () async {
        await watching().call(request());
        await uploads.finish(uploads.chunks.single, const NativeNetwork(-1005));
        final hold = Completer<void>();
        var reads = 0;
        final h = watching(
          saved: () async {
            if (++reads == 2) await hold.future;
            return policy;
          },
        );

        final pending = h.call(request());
        while (reads < 2) {
          await Future<void>.delayed(Duration.zero);
        }
        // Saved, and its stop-and-drop has not listed this chunk (yet, or it listed before the
        // resubmit started a task): only the handoff's own look after the resubmit can see it.
        await switchFile.write(on: false);
        expect(uploads.chunks, hasLength(1));
        hold.complete();
        await pending;
        expect(uploads.resubmits, 1);
        expect(uploads.chunks, isEmpty);
      });

      test(
        'a_rule_turned_to_wifi_only_at_the_submit_drops_the_chunk',
        () async {
          policy = const BackupPolicy(cellular: CellularUse.photos);
          uploads.beforeSubmit = () async => policy = const BackupPolicy();

          final answer = await watching().call(request());

          expect(answer.kind, UploadFailureKind.handedOver);
          expect(
            uploads.chunks,
            isEmpty,
            reason: 'it was made for mobile data',
          );
          expect(files(), isEmpty);
        },
      );
    });

    test('a_policy_that_is_gone_hands_nothing_new_over', () async {
      final h = live(saved: () async => null);

      final answer = await h.call(request());

      expect(answer.kind, UploadFailureKind.handedOver);
      expect(uploads.submitted, isEmpty);
      expect(files(), isEmpty);
    });

    for (final (from, to) in [
      (const BackupPolicy(), const BackupPolicy(cellular: CellularUse.photos)),
      (const BackupPolicy(cellular: CellularUse.photos), const BackupPolicy()),
    ]) {
      test(
        'a_network_rule_changed_while_the_chunk_is_written_hands_nothing_over_${to.cellular.name}',
        () async {
          policy = from;
          final h = live();

          final answer = await h.call(
            request(source: _Source(1 << 30, onRead: () => policy = to)),
          );

          expect(answer.kind, UploadFailureKind.handedOver);
          expect(uploads.submitted, isEmpty);
          expect(
            files(),
            isEmpty,
            reason: 'the copy made for the old rule went',
          );
        },
      );
    }

    test(
      'a_switch_turned_off_while_a_resubmit_waits_for_its_token_sends_nothing',
      () async {
        var on = true;
        var tokens = 0;
        final h = live(
          automatic: () async => on,
          accessToken: () async {
            // Three reads belong to the cut; the fourth is the resubmit's.
            if (++tokens == 4) on = false;
            return 'tok-$tokens';
          },
        );
        await h.call(request());
        await uploads.finish(uploads.chunks.single, const NativeNetwork(-1005));

        final answer = await h.call(request());

        expect((answer as UploadFailed).handoffStop, 'automatic-off');
        expect(uploads.resubmits, 0);
      },
    );

    test('a_network_rule_changed_while_a_resubmit_waits_for_its_token_sends_nothing', () async {
      var tokens = 0;
      final h = live(
        accessToken: () async {
          if (++tokens == 4) {
            policy = const BackupPolicy(cellular: CellularUse.photos);
          }
          return 'tok-$tokens';
        },
      );
      await h.call(request());
      await uploads.finish(uploads.chunks.single, const NativeNetwork(-1005));

      final answer = await h.call(request());

      expect(answer.kind, UploadFailureKind.handedOver);
      expect(uploads.resubmits, 0);
    });

    test(
      'turning_automatic_backup_off_during_the_run_stops_the_next_chunk',
      () async {
        var on = true;
        final h = live(automatic: () async => on);
        expect((await h.call(request())).kind, UploadFailureKind.handedOver);
        expect(uploads.submitted, hasLength(1));

        on = false;
        final answer = await h.call(request(item: video));

        expect(answer, isA<UploadFailed>());
        expect((answer as UploadFailed).handoffStop, 'automatic-off');
        expect(answer.handoffFull, isTrue);
        expect(uploads.submitted, hasLength(1), reason: 'nothing new went in');
        expect(files(), hasLength(1), reason: 'and no file was left');
      },
    );

    test(
      'a_switch_turned_off_while_the_chunk_is_written_hands_nothing_over',
      () async {
        var on = true;
        var reads = 0;
        final h = live(
          automatic: () async {
            // The first look is before the chunk is cut; the person turns it off after that.
            if (reads++ >= 1) on = false;
            return on;
          },
        );

        final answer = await h.call(request());

        expect((answer as UploadFailed).handoffStop, 'automatic-off');
        expect(uploads.submitted, isEmpty);
        expect(files(), isEmpty);
      },
    );

    test(
      'a_stricter_policy_during_the_run_counts_for_the_next_chunk',
      () async {
        policy = const BackupPolicy(cellular: CellularUse.photos);
        final h = live();
        await h.call(request());
        expect(uploads.directoryPolicies.last, NativeTransferPolicy.mobileData);

        policy = const BackupPolicy();
        await h.call(request(item: ItemKeyCodec.encode('asset-5', 'photo')));

        expect(
          uploads.directoryPolicies.last,
          NativeTransferPolicy.wifiOnly,
          reason: 'the policy is read again for every chunk',
        );
      },
    );

    test('an_item_the_start_could_not_put_in_order_gets_nothing_new', () async {
      final h = live(held: {photo});

      final answer = await h.call(request());

      expect(answer.kind, UploadFailureKind.handedOver);
      expect((answer as UploadFailed).handoffFull, isFalse);
      expect(uploads.submitted, isEmpty);
      expect(files(), isEmpty);
      // Another item of the run goes on.
      expect(
        (await h.call(request(item: video))).kind,
        UploadFailureKind.handedOver,
      );
      expect(uploads.submitted, hasLength(1));
    });

    test(
      'a_token_read_that_throws_after_the_submit_leaves_the_chunk_taken',
      () async {
        var reads = 0;
        final h = live(
          accessToken: () async {
            if (++reads >= 3) throw StateError('refresh failed');
            return 'tok-1';
          },
        );

        final answer = await h.call(request());

        expect(answer.kind, UploadFailureKind.handedOver);
        expect((answer as UploadFailed).handoffStop, isNull);
        expect(answer.handoffFull, isFalse);
        expect(uploads.submitted, hasLength(1));
        expect(uploads.purged, isEmpty);
      },
    );

    test('a_session_that_is_merely_replaced_purges_nothing', () async {
      var reads = 0;
      final h = live(
        accessToken: () async => ++reads >= 3 ? null : 'tok-1',
        signedOut: () async => false,
      );

      final answer = await h.call(request());

      expect(answer.kind, UploadFailureKind.handedOver);
      expect(uploads.submitted, hasLength(1), reason: 'the system has it');
      expect(
        uploads.purged,
        isEmpty,
        reason: 'the account may still be signed in',
      );
    });

    test('a_confirmed_sign_out_after_the_submit_purges_the_account', () async {
      var reads = 0;
      final h = live(
        accessToken: () async => ++reads >= 3 ? null : 'tok-1',
        signedOut: () async => true,
      );

      final answer = await h.call(request());

      expect(answer.kind, UploadFailureKind.signInRequired);
      expect(uploads.purged, hasLength(1));
    });

    test('a_chunk_that_starts_running_after_the_list_is_not_dropped', () async {
      await run(request());
      final old = uploads.chunks.single;
      await uploads.finish(old, const NativeAccepted(null));
      final other = ChunkHandoffRequest(
        itemKey: photo,
        path: '/api/v1/uploads/another',
        offset: 0,
        length: 100,
        last: false,
        source: _Source(1 << 30),
      );
      // The chunk belongs to another upload: it is stale, but a task starts on it after the list.
      uploads.afterList = () {
        uploads.start(old);
        uploads.afterList = null;
      };

      final answer = await live().call(other);

      expect(answer.kind, UploadFailureKind.handedOver);
      expect(uploads.refusedAcknowledge, 1);
      expect(uploads.chunks.single.id, old.id, reason: 'still there');
      expect(
        uploads.submitted,
        hasLength(1),
        reason: 'nothing written beside it',
      );
    });
  });

  test('a_signed_out_account_hands_nothing_over_and_leaves_no_file', () async {
    token = '';

    final kind = await run(request());

    expect(kind, UploadFailureKind.signInRequired);
    expect(uploads.submitted, isEmpty);
    expect(files(), isEmpty);
    expect(
      uploads.directoryPolicies,
      isEmpty,
      reason: 'not even the folder of a session is made',
    );
    expect(uploads.sessions, isEmpty);
  });

  test(
    'signing_out_while_the_chunk_is_being_written_hands_nothing_over',
    () async {
      final kind = await run(
        request(source: _Source(1 << 30, onRead: () => token = '')),
      );

      expect(kind, UploadFailureKind.signInRequired);
      expect(uploads.submitted, isEmpty);
      expect(files(), isEmpty);
    },
  );

  test('signing_out_between_the_folder_and_the_submit_leaves_no_session_no_chunk_and_no_file', () async {
    // The sign-out removes the secret and purges the account while the run is inside submit.
    uploads.beforeSubmit = () async {
      token = '';
      await uploads.purge('https://home.example.org|acct');
    };

    final kind = await run(request());

    expect(kind, UploadFailureKind.signInRequired);
    expect(uploads.chunks, isEmpty);
    expect(files(), isEmpty);
    expect(
      uploads.sessions,
      isEmpty,
      reason: 'the late submit made one; it is ended',
    );
    expect(
      uploads.purged,
      hasLength(2),
      reason: 'the handoff purged what it made',
    );
  });

  test('a_source_that_changed_or_cannot_be_read_leaves_no_file', () async {
    expect(
      await run(request(source: _Source(1 << 30, short: 3))),
      UploadFailureKind.sourceChanged,
    );
    expect(
      await run(request(source: _Source(1 << 30, broken: true))),
      UploadFailureKind.sourceUnreadable,
    );
    expect(uploads.submitted, isEmpty);
    expect(files(), isEmpty);
  });

  test('the_policy_chooses_the_session_per_resource', () async {
    policy = const BackupPolicy(cellular: CellularUse.photos);

    await run(request(item: photo));
    await run(request(item: video));

    expect(uploads.directoryPolicies, [
      NativeTransferPolicy.mobileData,
      NativeTransferPolicy.wifiOnly,
    ]);
  });

  test(
    'releasing_an_item_stops_its_task_and_drops_its_chunks_and_files',
    () async {
      await run(request());
      await run(request(item: video));

      await handoff().release(photo);

      expect(uploads.quiesced, [photo]);
      expect(uploads.chunks.map((c) => c.itemKey), [
        video,
      ], reason: 'only that item');
      expect(files(), hasLength(1));
    },
  );

  test(
    'an_item_whose_task_does_not_stop_keeps_its_chunks_for_the_next_run',
    () async {
      await run(request());
      uploads.quiet = false;

      await handoff().release(photo);

      expect(uploads.chunks, hasLength(1));
      expect(files(), hasLength(1));
    },
  );

  test('the_chunk_size_of_a_run_follows_the_network', () {
    const wifi = DeviceConditions(
      network: NetworkState(link: NetworkLink.wifi),
    );
    const mobile = DeviceConditions(
      network: NetworkState(link: NetworkLink.cellular),
    );
    expect(nativeChunkBytesFor(wifi), 32 << 20);
    expect(nativeChunkBytesFor(mobile), 8 << 20);
  });
}
