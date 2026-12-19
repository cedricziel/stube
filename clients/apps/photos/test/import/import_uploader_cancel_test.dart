import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/import_uploader.dart';
import 'package:stube_core/upload.dart';

import 'link_support.dart';
import 'planner_support.dart';
import 'support.dart';
import 'upload_support.dart';

// Counts the sources it hands out, so a test can tell one was opened.
final class _CountingSources implements StagedUploadSources {
  int made = 0;

  @override
  UploadSource of(ImportItemRow item) {
    made++;
    return const NoSources().of(item);
  }
}

void main() {
  late ImportQueue queue;
  late FakeUploads uploads;
  late _CountingSources sources;
  late ImportUploader uploader;
  final bytes = bytesOf(80);
  final hash = blake3Of(bytes);

  setUp(() async {
    queue = await openQueue(newKey: countingKeys());
    final files = FakeFilesLinks();
    uploads = FakeUploads(queue, onStored: files.claims.add);
    sources = _CountingSources();
    uploader = ImportUploader(
      queue: queue,
      uploads: uploads,
      sources: sources,
      now: () => DateTime.utc(2026, 4, 1, 12),
      jitter: () => 1,
    );
    await batch(queue);
    await queue.addItem(
      id: 'i1',
      batchId: 'b1',
      part: 'single',
      stagedName: 'i1.bin',
      displayName: 'IMG_i1.jpg',
      mediaType: 'image/jpeg',
      size: bytes.length,
    );
    await queue.recordHash('i1', blake3: hash, size: bytes.length);
    await queue.decide(
      'i1',
      ifCreateKey: (await queue.item('i1'))!.createKey,
      state: 'uploading',
    );
  });
  tearDown(() => queue.close());

  Future<ImportItemRow> row() async => (await queue.item('i1'))!;

  // Nothing was opened, called or written: the item can be uploaded later.
  Future<void> expectUntouched(ImportItemRow before) async {
    expect(sources.made, 0, reason: 'no source opened');
    expect(uploads.calls, isEmpty, reason: 'the adapter was not called');
    expect(await row(), before, reason: 'no write, no attempt counted');
  }

  group('a cancel that comes before the request stops it', () {
    test('a_cancel_that_was_already_done_opens_nothing', () async {
      final before = await row();

      final outcome = await uploader.upload('i1', cancel: Future<void>.value());

      expect(outcome.step, UploadStep.cancelled);
      await expectUntouched(before);
    });

    test('a_cancel_during_the_queue_reads_opens_nothing', () async {
      final before = await row();
      final cancel = Completer<void>();

      // The call runs to its first await; the cancel arrives in the reads.
      final pending = uploader.upload('i1', cancel: cancel.future);
      cancel.complete();
      final outcome = await pending;

      expect(outcome.step, UploadStep.cancelled);
      await expectUntouched(before);
    });

    test('the_item_uploads_after_a_cancel_before_the_request', () async {
      await uploader.upload('i1', cancel: Future<void>.value());

      final outcome = await uploader.upload('i1');

      expect(outcome.step, UploadStep.uploaded);
      expect(sources.made, 1);
      expect(uploads.calls, hasLength(1));
    });
  });

  group('a cancel that fails counts as a cancel and escapes nowhere', () {
    // The documented rule: a broken signal stops the request, which writes
    // nothing; no error of it is thrown or left unhandled.
    test('a_cancel_future_already_failed_is_handled', () async {
      final before = await row();
      final uncaught = <Object>[];
      UploadOutcome? outcome;

      await runZonedGuarded(() async {
        outcome = await uploader.upload(
          'i1',
          cancel: Future<void>.error(StateError('signal')),
        );
        // Let any error that escaped reach the zone.
        await Future<void>.delayed(const Duration(milliseconds: 20));
      }, (error, stack) => uncaught.add(error));

      expect(uncaught, isEmpty);
      expect(outcome!.step, UploadStep.cancelled);
      await expectUntouched(before);
    });

    test('a_cancel_future_failing_during_the_reads_is_handled', () async {
      final before = await row();
      final uncaught = <Object>[];
      UploadOutcome? outcome;

      await runZonedGuarded(() async {
        final cancel = Completer<void>();
        final pending = uploader.upload('i1', cancel: cancel.future);
        cancel.completeError(StateError('signal'));
        outcome = await pending;
        await Future<void>.delayed(const Duration(milliseconds: 20));
      }, (error, stack) => uncaught.add(error));

      expect(uncaught, isEmpty);
      expect(outcome!.step, UploadStep.cancelled);
      await expectUntouched(before);
    });

    test('a_cancel_that_fails_in_flight_discards_the_reply', () async {
      final uncaught = <Object>[];
      UploadOutcome? outcome;

      await runZonedGuarded(() async {
        final fail = Completer<void>();
        uploads.during = () async => fail.completeError(StateError('signal'));
        outcome = await uploader.upload('i1', cancel: fail.future);
        await Future<void>.delayed(const Duration(milliseconds: 20));
      }, (error, stack) => uncaught.add(error));

      expect(uncaught, isEmpty);
      expect(outcome!.step, UploadStep.cancelled);
      expect((await row()).state, 'uploading', reason: 'nothing written');
    });
  });

  group('an ordinary run is unchanged', () {
    test('a_cancel_that_never_comes_uploads', () async {
      final outcome = await uploader.upload(
        'i1',
        cancel: Completer<void>().future,
      );

      expect(outcome.step, UploadStep.uploaded);
      expect(sources.made, 1);
      expect(uploads.calls, hasLength(1));
      expect((await row()).state, 'linking');
    });

    test('no_cancel_uploads', () async {
      expect((await uploader.upload('i1')).step, UploadStep.uploaded);
      expect(sources.made, 1);
    });

    test('a_cancel_after_the_reply_changes_nothing', () async {
      final cancel = Completer<void>();

      final outcome = await uploader.upload('i1', cancel: cancel.future);
      cancel.complete();
      await Future<void>.delayed(Duration.zero);

      expect(outcome.step, UploadStep.uploaded);
      expect((await row()).state, 'linking');
    });
  });
}
