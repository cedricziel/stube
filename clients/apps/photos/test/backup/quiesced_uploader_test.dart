// What the open-app run does about the system's task for an item before it sends the item itself:
// it never writes beside a task that may still run, and it never stops the person's backup for a
// journal it cannot read.

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/ledger_upload_state_store.dart';
import 'package:photos/backup/native_uploads.dart';
import 'package:photos/backup/quiesced_uploader.dart';
import 'package:stube_core/upload.dart';

import 'support/fake_native_uploads.dart';

const _account = 'https://home.example.org|acct';
const _url = 'https://home.example.org/api/v1/uploads/u-1';

final class _Inner implements ResumableUploader {
  var uploads = 0;

  @override
  int get chunkBytes => 1;

  @override
  Future<UploadResult> upload({
    required String itemKey,
    required String blake3,
    required int size,
    required UploadSource source,
    Future<void>? cancel,
    PresenceChecked? presence,
    void Function(int bytes)? onProgress,
  }) async {
    uploads++;
    return const UploadFailed(UploadFailureKind.cancelled);
  }

  @override
  Future<PresenceResult> checkPresence(
    Iterable<String> blake3, {
    Future<void>? cancel,
  }) => throw UnimplementedError();
}

final class _NoSource implements UploadSource {
  @override
  Stream<List<int>> open(int offset, int length) => const Stream.empty();
}

void main() {
  late Directory dir;
  late FakeNativeUploads uploads;
  late _Inner inner;
  final photo = ItemKeyCodec.encode('asset-1', 'photo');

  Future<NativeChunk> chunkOf() async {
    final id = 'c${uploads.submitted.length}';
    File('${dir.path}/$id').writeAsBytesSync(List.filled(10, 1));
    await uploads.submit(
      _account,
      NativeTransferPolicy.wifiOnly,
      id: id,
      itemKey: photo,
      file: id,
      url: _url,
      offset: 0,
      length: 10,
      headers: const {},
      authorization: 'Bearer old',
    );
    return uploads.chunks.firstWhere((c) => c.id == id);
  }

  Future<UploadResult> upload() => QuiescedResumableUploader(
    inner,
    uploads,
    _account,
  ).upload(itemKey: photo, blake3: 'b', size: 10, source: _NoSource());

  setUp(() {
    dir = Directory.systemTemp.createTempSync('quiesced');
    uploads = FakeNativeUploads(dir);
    inner = _Inner();
  });
  tearDown(() => dir.deleteSync(recursive: true));

  test(
    'a_task_that_runs_is_stopped_and_its_chunk_dropped_before_the_item_is_sent',
    () async {
      await chunkOf();

      await upload();

      expect(uploads.quiesced, [photo]);
      expect(uploads.chunks, isEmpty);
      expect(inner.uploads, 1);
    },
  );

  test('a_task_that_cannot_be_told_to_stop_leaves_the_item_busy', () async {
    await chunkOf();
    uploads.failingFor['quiesce'] = photo;

    final result = await upload();

    expect(result, isA<UploadFailed>());
    expect((result as UploadFailed).kind, UploadFailureKind.busy);
    expect(
      inner.uploads,
      0,
      reason: 'nothing is written beside a task that may run',
    );
    expect(uploads.chunks, hasLength(1));
  });

  test('a_task_that_started_after_the_list_leaves_the_item_busy', () async {
    final made = await chunkOf();
    await uploads.finish(made, const NativeNetwork(-1005));
    uploads.afterList = () {
      uploads.start(made);
      uploads.afterList = null;
    };

    final result = await upload();

    expect((result as UploadFailed).kind, UploadFailureKind.busy);
    expect(inner.uploads, 0);
    expect(
      uploads.chunks.single.id,
      made.id,
      reason: 'not dropped from under its task',
    );
  });

  test(
    'a_journal_that_cannot_be_read_does_not_stop_the_persons_backup',
    () async {
      await chunkOf();
      uploads.failing['list'] = StateError('journal');

      await upload();

      expect(inner.uploads, 1);
    },
  );

  test(
    'one_acknowledge_that_fails_does_not_keep_the_others_from_being_tried',
    () async {
      final one = await chunkOf();
      final two = await chunkOf();
      await uploads.finish(one, const NativeNetwork(-1005));
      await uploads.finish(two, const NativeNetwork(-1005));
      uploads.failingAcknowledge.add(one.id);

      await upload();

      expect(uploads.chunks.map((c) => c.id), [
        one.id,
      ], reason: 'the other one went');
      expect(inner.uploads, 1);
    },
  );
}
