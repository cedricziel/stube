import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_api/stube_api.dart' show StubeClient;
import 'package:stube_core/desktop_folder.dart';
import 'package:stube_core/mac_journal.dart';
import 'package:stube_core/offline_draft.dart';
import 'package:stube_core/stube_core.dart';
import 'package:test/test.dart';

/// Accepts the new file, then has no room for its bytes.
final class _FullDisk implements File {
  @override
  Future<File> create({bool recursive = false, bool exclusive = false}) async =>
      this;
  @override
  Future<File> writeAsBytes(
    List<int> bytes, {
    FileMode mode = FileMode.write,
    bool flush = false,
  }) => throw const FileSystemException('No space left');
  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

void main() {
  const parent = '00000000-0000-4000-8000-000000000001';
  const folder = 'stube:files:folder:$parent';
  const id = 'stube:files:file:00000000-0000-4000-8000-000000000002';
  const name = 'Trip.txt';
  final original = digest([1]);
  final VerifiedDocument document = (
    id: id,
    name: name,
    hash: original,
    version: 3,
  );
  FilesNode node(String hash, int version, {String? visibleParent = folder}) =>
      FilesNode.parse({
        'id': id,
        'parent': visibleParent,
        'content_version': version,
        'blake3': hash,
        'origin': 'managed',
        'kind': 'file',
        'name': name,
      }, 'test');
  test('a failed recovery leaves the draft and no empty folder', () async {
    final base = Directory.systemTemp.createTempSync();
    addTearDown(() => base.deleteSync(recursive: true));
    final documents = Directory('${base.path}/Documents')..createSync();
    // Longer than a file system entry, so the last step of the export fails.
    final long = await OfflineDraft.stage(
      base,
      folder,
      (id: id, name: '${'a' * 300}.txt', hash: original, version: 3),
      [2],
    );
    await expectLater(
      long.recover(documents),
      throwsA(isA<FileSystemException>()),
    );
    expect(documents.listSync(), isEmpty);
    expect(await OfflineDraft.restore(base), isNotNull);
  });

  late Directory temp;
  late OfflineDraft draft;
  late int status, checks, sends;
  late bool active;
  late StubeClient client;
  setUp(() async {
    temp = Directory.systemTemp.createTempSync();
    draft = await OfflineDraft.stage(temp, folder, document, [2]);
    status = 204;
    checks = 0;
    sends = 0;
    active = true;
    client = StubeClient(
      baseUrl: Uri.https('example.org'),
      httpClient: MockClient((request) async {
        checks++;
        expect(request.method, 'PUT');
        expect(
          request.url.path,
          '/api/files/v1/files/${id.split(':').last}/content',
        );
        expect(request.headers['if-match'], '"3"');
        expect(request.headers.containsKey('idempotency-key'), isFalse);
        expect(jsonDecode(request.body), {
          'check': {'parent': parent, 'name': name},
        });
        if (status == 0) throw http.ClientException('offline');
        return http.Response('', status);
      }),
    );
  });
  tearDown(() => temp.deleteSync(recursive: true));
  Future<bool> attempt() => draft.withApproval(
    client,
    active: () => active,
    send: (bytes) async {
      expect(bytes, [2]);
      sends++;
    },
  );
  test('lost_reply_keeps_later_edit', () async {
    final copy = await OfflineDraft.restore(temp);
    expect(copy!.key, draft.key);
    expect(copy.body, draft.body);
    expect(jsonDecode(copy.body), {
      'guarded': {
        'parent': parent,
        'name': name,
        'blob': digest([2]),
      },
    });
    expect(copy.reconcile(node(digest([2]), 4), [3]), DraftDecision.laterEdit);
    expect(copy.reconcile(node(original, 3), [2]), DraftDecision.retry);
    expect(copy.reconcile(node(original, 4), [2]), DraftDecision.review);
    expect(copy.reconcile(node(digest([2]), 4), [2]), DraftDecision.confirmed);
  });
  test('stop_exports_unsent_snapshot', () async {
    final saved = await draft.recover(temp);
    expect(await saved.readAsBytes(), [2]);
    expect(await OfflineDraft.restore(temp), isNull);
  });
  test('direct_file_edit_does_not_authorize_hidden_parent_on_resume', () async {
    final pending = await OfflineDraft.restore(temp);
    final hidden = node(original, 3, visibleParent: null);
    expect(pending!.reconcile(hidden, [2]), DraftDecision.review);
    expect(
      pending.reconcile(node(digest([2]), 4, visibleParent: null), [2]),
      DraftDecision.review,
    );

    // The parent can also disappear after listing but before transfer.
    expect(pending.reconcile(node(original, 3), [2]), DraftDecision.retry);
    status = 412;
    draft = pending;
    expect(await attempt(), isFalse);
    expect(checks, 1);
    expect(sends, 0);
    final retained = await OfflineDraft.restore(temp);
    expect(retained!.key, pending.key);
    expect(await (await retained.recover(temp)).readAsBytes(), [2]);
  });
  test('revocation_blocks_resume', () async {
    expect(await attempt(), isTrue);
    status = 403;
    expect(await attempt(), isFalse);
    expect(checks, 2);
    expect(sends, 1);
    expect(await OfflineDraft.restore(temp), isNotNull);
  });
  test(
    'missing_ambiguous_stale_or_unsupported_check_sends_zero_bytes',
    () async {
      for (final response in [
        0,
        200,
        201,
        302,
        400,
        401,
        403,
        404,
        409,
        412,
        500,
      ]) {
        status = response;
        expect(await attempt(), isFalse);
      }
      expect(sends, 0);
    },
  );
  test('second_stage_keeps_unsent_bytes', () async {
    await expectLater(
      OfflineDraft.stage(temp, folder, document, [3]),
      throwsA(isA<FileSystemException>()),
    );
    expect((await OfflineDraft.restore(temp))!.key, draft.key);
  });
  test('damaged_identity_cannot_retarget_retry', () async {
    final intent = File('${temp.path}/pending/intent');
    await intent.writeAsString(
      (await intent.readAsString()).replaceFirst(
        id,
        id.replaceFirst('002', '003'),
      ),
    );
    await expectLater(OfflineDraft.restore(temp), throwsFormatException);
  });
  test('unreadable_draft_is_set_aside_byte_for_byte', () async {
    final damaged = [0xff, 0xfe, 0x7b, 0x00];
    await File('${temp.path}/pending/intent').writeAsBytes(damaged);
    await expectLater(OfflineDraft.restore(temp), throwsFormatException);
    final kept = await OfflineDraft.setAside(
      temp,
      temp,
      prefix: 'Unreadable-',
      note: 'Why',
    );
    expect(await OfflineDraft.setAsideData(kept).readAsBytes(), damaged);
    expect(await File('${kept.path}/Read me.txt').readAsString(), 'Why');
    expect(await OfflineDraft.restore(temp), isNull);
    expect(temp.listSync(), hasLength(1));
  });
  test('draft_that_cannot_be_set_aside_stays', () async {
    final intent = File('${temp.path}/pending/intent');
    await intent.writeAsString('{');
    await expectLater(
      OfflineDraft.setAside(
        temp,
        Directory('${temp.path}/missing'),
        prefix: 'Unreadable-',
        note: 'Why',
      ),
      throwsA(isA<FileSystemException>()),
    );
    expect(await intent.readAsString(), '{');
  });
  test('failed_write_keeps_the_draft_and_no_partial_copy', () async {
    final intent = File('${temp.path}/pending/intent');
    await intent.writeAsString('{');
    await expectLater(
      IOOverrides.runZoned(
        () => OfflineDraft.setAside(
          temp,
          temp,
          prefix: 'Unreadable-',
          note: 'Why',
        ),
        createFile: (path) => path.endsWith('/.saving')
            ? _FullDisk()
            : Zone.root.run(() => File(path)),
      ),
      throwsA(isA<FileSystemException>()),
    );
    expect(await intent.readAsString(), '{');
    expect(temp.listSync(), hasLength(1));
  });
  test('stop_during_preflight', () async {
    var calls = 0;
    expect(
      await draft.withApproval(
        client,
        active: () => ++calls == 1,
        send: (_) async => fail('draft sent'),
      ),
      isFalse,
    );
  });
  test('stopped_before_retry', () async {
    active = false;
    expect(await attempt(), isFalse);
    expect(checks, 0);
  });
}
