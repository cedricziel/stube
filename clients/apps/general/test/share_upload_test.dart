import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:general/sharing/share_upload.dart';
import 'package:general/sharing/shared_uploads_host.dart';
import 'package:stube_core/hashing.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_core/upload.dart';

List<int> pdf(String body) => utf8.encode('%PDF-1.7\n$body');

String blake3Of(List<int> bytes) =>
    (Blake3Hasher()..update(bytes)).finalizeHex();

UploadCompleted completed(String blake3, int size, int n) => UploadCompleted(
  BlobUploadCompletion(
    blake3: blake3,
    claimExpiresAt: DateTime.utc(2031),
    sha256: 'aa' * 32,
    size: size,
    uploadId: 'upload-$n',
  ),
);

/// A share of the given file contents, with a fake upload client that holds what it was sent.
class Rig {
  Rig(this.temp, List<List<int>> contents, {List<String>? types}) {
    for (var i = 0; i < contents.length; i++) {
      files.add(
        SharedFileInfo(
          index: i,
          name: 'file-$i.pdf',
          type: types?[i] ?? 'application/pdf',
          size: contents[i].length,
        ),
      );
      _bytes.add(contents[i]);
    }
  }

  final Directory temp;
  final files = <SharedFileInfo>[];
  final _bytes = <List<int>>[];
  final staged = <int>[];
  final sent = <String>[];
  var discards = 0;

  /// Decides what an upload answers; the default stores the bytes and completes.
  Future<UploadResult> Function(int call, String itemKey)? answer;
  var calls = 0;

  Future<StagedCopy?> stage(int index) async {
    staged.add(index);
    final file = File('${temp.path}/copy-$index');
    await file.writeAsBytes(_bytes[index]);
    return StagedCopy(file, _bytes[index].length);
  }

  Future<void> discard() async {
    discards++;
    for (final entry in temp.listSync()) {
      entry.deleteSync();
    }
  }

  Future<UploadResult> upload({
    required String itemKey,
    required String blake3,
    required int size,
    required UploadSource source,
    Future<void>? cancel,
  }) async {
    final call = ++calls;
    final custom = answer;
    if (custom != null) {
      final result = await custom(call, itemKey);
      if (result is UploadCompleted) sent.add(itemKey);
      return result;
    }
    final read = <int>[];
    await for (final chunk in source.open(0, size)) {
      read.addAll(chunk);
    }
    expect(blake3Of(read), blake3);
    sent.add(itemKey);
    return completed(blake3, size, call);
  }

  ShareUpload share() => ShareUpload(
    shareId: 'share-1',
    files: files,
    stage: stage,
    discard: discard,
    upload: upload,
  );

  int get copiesLeft => temp.listSync().length;
}

void main() {
  late Directory temp;

  setUp(() => temp = Directory.systemTemp.createTempSync('share-upload'));
  tearDown(() => temp.deleteSync(recursive: true));

  test('pdf_share_uploads_once_and_hands_claims_to_the_host', () async {
    final first = pdf('one');
    final second = pdf('two two');
    final rig = Rig(temp, [first, second]);

    final result = await rig.share().run();

    expect(result, isA<ShareUploaded>());
    final uploads = (result as ShareUploaded).uploads;
    expect(rig.sent, ['share-1:0', 'share-1:1']);
    expect(rig.staged, [0, 1], reason: 'each file is copied once');
    expect(
      [for (final u in uploads) u.blake3],
      [blake3Of(first), blake3Of(second)],
    );
    expect([for (final u in uploads) u.size], [first.length, second.length]);
    expect(uploads.first.uploadId, 'upload-1');
    expect(uploads.first.claimExpiresAt, DateTime.utc(2031));
    expect(rig.copiesLeft, 0, reason: 'the copies are deleted');
    // What the host gets holds claims, never bytes, a path or an address.
    final handoff = SharedUploadsHandoff(
      moduleId: 'files',
      path: '/save',
      householdId: 'stube:core:household:home',
      uploads: uploads,
    );
    expect('$handoff ${uploads.first}', isNot(contains(temp.path)));
    expect('$handoff', isNot(contains('content://')));
  });

  test('quota_exceeded_shows_scope_and_stays', () async {
    final rig = Rig(temp, [pdf('big')]);
    rig.answer = (_, _) async => UploadServerFailure(
      status: 507,
      problemType: 'urn:stube:problem:insufficient-storage',
      scope: 'household',
    );
    final share = rig.share();

    final result = await share.run();

    expect(result, isA<ShareUploadStopped>());
    final stopped = result as ShareUploadStopped;
    expect(stopped.problem, ShareProblem.quota);
    expect(stopped.scope, 'household');
    expect(stopped.message, contains('household'));
    expect(stopped.retryable, isFalse);
    expect(rig.copiesLeft, 1, reason: 'the share stays for a retry');
    await share.close();
    expect(rig.copiesLeft, 0);
  });

  test('a_quota_says_what_is_full_and_whom_to_ask', () {
    String words(String? scope) =>
        shareProblemMessage(ShareProblem.quota, scope: scope);

    expect(
      words('account'),
      'Your storage is full. Delete files for good or ask a household admin '
      'for more space.',
    );
    expect(
      words('household'),
      "This household's storage is full. Ask a household admin for more space.",
    );
    expect(
      words('instance'),
      'The server is out of space. Ask whoever runs it to make room.',
    );
    for (final scope in ['new-level', null]) {
      expect(
        words(scope),
        'There is no space left for this upload. Ask a household admin.',
      );
    }
  });

  test('cancel_stops_the_upload_and_deletes_the_copies', () async {
    final rig = Rig(temp, [pdf('slow')]);
    final reached = Completer<void>();
    rig.answer = (_, _) async {
      reached.complete();
      await Completer<void>().future.timeout(
        const Duration(milliseconds: 100),
        onTimeout: () {},
      );
      return const UploadFailed(UploadFailureKind.cancelled);
    };
    final share = rig.share();
    final running = share.run();
    await reached.future;

    await share.cancel();

    expect(await running, isA<ShareUploadCancelled>());
    expect(rig.copiesLeft, 0);
    expect(rig.discards, greaterThan(0));
    expect(await share.run(), isA<ShareUploadCancelled>());
    expect(rig.calls, 1, reason: 'nothing starts after a cancel');
  });

  test('the_cancel_signal_reaches_the_upload_client', () async {
    final rig = Rig(temp, [pdf('x')]);
    final signalled = Completer<bool>();
    final share = ShareUpload(
      shareId: 's',
      files: rig.files,
      stage: rig.stage,
      discard: rig.discard,
      upload:
          ({
            required itemKey,
            required blake3,
            required size,
            required source,
            cancel,
          }) async {
            unawaited(cancel!.then((_) => signalled.complete(true)));
            return const UploadFailed(UploadFailureKind.network);
          },
    );
    await share.run();
    await share.cancel();
    expect(await signalled.future, isTrue);
  });

  test('a_file_that_is_not_a_pdf_uploads_nothing', () async {
    final rig = Rig(temp, [utf8.encode('GIF89a not a pdf')]);

    final result = await rig.share().run();

    expect((result as ShareUploadStopped).problem, ShareProblem.notSupported);
    expect(rig.calls, 0);
  });

  test('a_type_hub_does_not_take_uploads_nothing', () async {
    final rig = Rig(temp, [pdf('x')], types: ['image/png']);

    final result = await rig.share().run();

    expect((result as ShareUploadStopped).problem, ShareProblem.notSupported);
    expect(rig.calls, 0);
    expect(
      rig.staged,
      isEmpty,
      reason: 'nothing is copied for a type Hub refuses',
    );
  });

  test('a_copy_that_is_not_the_size_it_says_uploads_nothing', () async {
    final rig = Rig(temp, [pdf('abc')]);
    final share = ShareUpload(
      shareId: 's',
      files: rig.files,
      stage: (index) async {
        final copy = await rig.stage(index);
        return StagedCopy(copy!.file, copy.size + 1);
      },
      discard: rig.discard,
      upload: rig.upload,
    );

    final result = await share.run();

    expect((result as ShareUploadStopped).problem, ShareProblem.unreadable);
    expect(rig.calls, 0);
  });

  test('a_link_in_the_cache_is_not_followed', () async {
    final outside = File('${temp.path}/outside')..writeAsBytesSync(pdf('x'));
    final link = Link('${temp.path}/link')..createSync(outside.path);
    final rig = Rig(temp, [pdf('x')]);
    final share = ShareUpload(
      shareId: 's',
      files: rig.files,
      stage: (_) async => StagedCopy(File(link.path), outside.lengthSync()),
      discard: () async {},
      upload: rig.upload,
    );

    final result = await share.run();

    expect((result as ShareUploadStopped).problem, ShareProblem.unreadable);
    expect(rig.calls, 0);
  });

  test('a_retry_does_not_send_a_finished_file_again', () async {
    final rig = Rig(temp, [pdf('one'), pdf('two')]);
    rig.answer = (call, itemKey) async {
      if (call == 2) return const UploadFailed(UploadFailureKind.network);
      final index = int.parse(itemKey.split(':').last);
      return completed('${'0' * 63}$index', 1, call);
    };
    final share = rig.share();

    final first = await share.run();
    expect(first, isA<ShareUploadStopped>());
    expect((first as ShareUploadStopped).retryable, isTrue);
    expect(first.problem, ShareProblem.offline);
    final second = await share.run();

    expect(second, isA<ShareUploaded>());
    expect(rig.sent, ['share-1:0', 'share-1:1']);
    expect(rig.calls, 3, reason: 'file 0 once, file 1 twice');
    expect(rig.staged, [
      0,
      1,
    ], reason: 'copied once each, not once per attempt');
  });

  test('a_second_send_while_one_is_running_is_the_same_upload', () async {
    final rig = Rig(temp, [pdf('one')]);
    final gate = Completer<void>();
    rig.answer = (call, _) async {
      await gate.future;
      return completed('1' * 64, 1, call);
    };
    final share = rig.share();

    final a = share.run();
    final b = share.run();
    gate.complete();
    await Future.wait([a, b]);

    expect(rig.calls, 1);
  });

  test('a_server_that_refuses_the_account_stops_for_good', () async {
    final rig = Rig(temp, [pdf('one')]);
    rig.answer = (_, _) async =>
        const UploadFailed(UploadFailureKind.forbidden);

    final result = await rig.share().run() as ShareUploadStopped;

    expect(result.problem, ShareProblem.forbidden);
    expect(result.retryable, isFalse);
  });

  test('an_upload_client_that_throws_is_a_retryable_failure', () async {
    final rig = Rig(temp, [pdf('one')]);
    rig.answer = (_, _) async => throw StateError('boom');

    final result = await rig.share().run() as ShareUploadStopped;

    expect(result.problem, ShareProblem.failed);
    expect(result.retryable, isTrue);
    expect(result.message, isNot(contains('boom')));
  });
}
