import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/stube_photos.dart';

import 'support/send_copy_fixture.dart';

const _assetId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-000000000001';
const _uuid = '018f0f3e-8b2a-7c11-9a4d-000000000001';

/// A JPEG that carries bytes that look like location metadata, so a save that re-encoded or
/// stripped it would differ.
Uint8List _jpegWithMetadata() => Uint8List.fromList([
  0xFF,
  0xD8,
  0xFF,
  0xE1,
  ...ascii.encode('Exif\u0000\u0000GPSLatitude=48.1;GPSLongitude=11.5'),
  for (var i = 0; i < 4000; i++) i % 251,
  0xFF,
  0xD9,
]);

void main() {
  late Directory work;
  late Directory root;
  late AccountSession session;
  late FakeSharer sharer;
  late FakeSaver saver;
  late PhotosSendCopyService service;
  late List<http.BaseRequest> requests;

  setUp(() async {
    work = await Directory.systemTemp.createTemp('photos-save-copy');
    root = Directory('${work.path}/tmp')..createSync();
    session = await sendCopySession(
      Directory('${work.path}/locks')..createSync(),
    );
    sharer = FakeSharer();
    saver = FakeSaver();
    service = PhotosSendCopyService(
      sharer: sharer,
      saver: saver,
      tempRoot: () async => root,
      sweepsShareCache: false,
      teardownWait: const Duration(milliseconds: 100),
    );
    requests = [];
  });

  tearDown(() => work.delete(recursive: true));

  OwnerAlbumContentsClient clientOver(
    Future<http.StreamedResponse> Function(http.BaseRequest request) respond,
  ) => OwnerAlbumContentsClient(
    session: session,
    httpClient: MockClient.streaming((request, body) {
      requests.add(request);
      return respond(request);
    }),
    isCurrent: () => true,
    onAuthenticationFailure: (_) async {},
    endSessionOnAuthenticationFailure: false,
  );

  http.StreamedResponse ok(List<int> bytes) =>
      http.StreamedResponse(Stream.value(bytes), 200);

  Future<PhotosSendCopyResult> save(
    OwnerAlbumContentsClient client, {
    ThumbnailTransfer? transfer,
    bool Function()? isCurrent,
  }) => service.save(
    client: client,
    assetId: _assetId,
    transfer: transfer ?? ThumbnailTransfer(),
    isCurrent: isCurrent ?? () => true,
  );

  List<String> leftoverFolders() =>
      Directory('${root.path}/stube-send-copy')
          .listSync()
          .map((e) => e.path)
          .toList();

  test(
    'save_adds_the_original_bytes_unchanged_and_deletes_the_temp_file',
    () async {
      final original = _jpegWithMetadata();

      final result = await save(clientOver((_) async => ok(original)));

      expect(result.status, PhotosSendCopyStatus.saved);
      expect(requests, hasLength(1));
      expect(requests.single.url.path, '/api/photos/v1/assets/$_uuid/original');
      expect(requests.single.url.query, isEmpty);
      expect(requests.single.headers, isNot(contains('range')));
      final added = saver.saved.single;
      expect(
        added.bytes,
        original,
        reason: 'metadata included, nothing re-encoded',
      );
      expect(added.file.name, 'Photo.jpg');
      expect(File(added.file.path).existsSync(), isFalse);
      expect(leftoverFolders(), isEmpty);
      expect(sharer.shared, isEmpty, reason: 'saving shares nothing');
    },
  );

  for (final (header, name) in [
    (
      'attachment; filename="2026-07-12_100000.heic"; '
          "filename*=UTF-8''2026-07-12_100000.heic",
      '2026-07-12_100000.jpg',
    ),
    (
      "inline; filename=\"See_.jpg\"; filename*=UTF-8''See%C3%A9.jpg",
      'Seeé.jpg',
    ),
    ("attachment; filename*=UTF-8''..%2F..%2Fsecret.jpg", '_.._secret.jpg'),
    ("attachment; filename*=UTF-8''%FF.jpg", 'Photo.jpg'),
    ('attachment', 'Photo.jpg'),
  ]) {
    test('a saved photo is called $name for $header', () async {
      final result = await save(
        clientOver(
          (_) async => http.StreamedResponse(
            Stream.value(_jpegWithMetadata()),
            200,
            headers: {'content-disposition': header},
          ),
        ),
      );

      expect(result.status, PhotosSendCopyStatus.saved);
      final file = saver.saved.single.file;
      expect(file.name, name);
      expect(file.path, endsWith('/Photo.jpg'));
    });
  }

  test('save_twice_remembers_it_and_adds_a_second_copy_when_asked', () async {
    expect(service.hasSaved(session, _assetId), isFalse);

    await save(clientOver((_) async => ok(_jpegWithMetadata())));
    expect(service.hasSaved(session, _assetId), isTrue);
    await save(clientOver((_) async => ok(_jpegWithMetadata())));

    expect(saver.saved, hasLength(2));
  });

  test('save_refused_by_the_device_says_why_and_is_not_remembered', () async {
    final cases = {
      PhotosCopySaveFailure.permissionDenied:
          PhotosSendCopyStatus.permissionDenied,
      PhotosCopySaveFailure.noSpace: PhotosSendCopyStatus.noSpace,
      PhotosCopySaveFailure.unsupported: PhotosSendCopyStatus.unsupported,
      PhotosCopySaveFailure.other: PhotosSendCopyStatus.failed,
    };
    for (final entry in cases.entries) {
      saver.failure = entry.key;

      final result = await save(
        clientOver((_) async => ok(_jpegWithMetadata())),
      );

      expect(result.status, entry.value, reason: '${entry.key}');
      expect(service.hasSaved(session, _assetId), isFalse);
      expect(leftoverFolders(), isEmpty);
    }
  });

  test('save_remembers_a_photo_for_its_own_account_only', () async {
    await save(clientOver((_) async => ok(_jpegWithMetadata())));
    final other = AccountSession(
      record: AccountRecord(
        server: session.record.server,
        accountId: 'stube:identity:user:someone-else',
        name: 'Synthetic Sam',
      ),
      server: session.server,
      tokens: session.tokens,
    );
    final otherServer = AccountSession(
      record: AccountRecord(
        server: Uri.parse('https://other.example'),
        accountId: session.record.accountId,
        name: 'Synthetic Alex',
      ),
      server: session.server,
      tokens: session.tokens,
    );

    expect(service.hasSaved(session, _assetId), isTrue);
    expect(service.hasSaved(other, _assetId), isFalse);
    expect(service.hasSaved(otherServer, _assetId), isFalse);
  });

  test('save_without_permission_hands_nothing_to_the_device', () async {
    saver.allowed = false;
    var committing = 0;

    final result = await service.save(
      client: clientOver((_) async => ok(_jpegWithMetadata())),
      assetId: _assetId,
      transfer: ThumbnailTransfer(),
      isCurrent: () => true,
      onCommitting: () => committing++,
    );

    expect(result.status, PhotosSendCopyStatus.permissionDenied);
    expect(saver.saved, isEmpty);
    expect(committing, 0, reason: 'nothing was handed to the device');
    expect(leftoverFolders(), isEmpty);
  });

  test('save_hands_over_exactly_once_and_only_after_permission', () async {
    final order = <String>[];
    saver.accessGate = Completer<void>();
    final pending = service.save(
      client: clientOver((_) async => ok(_jpegWithMetadata())),
      assetId: _assetId,
      transfer: ThumbnailTransfer(),
      isCurrent: () => true,
      onCommitting: () => order.add('committing:${saver.saved.length}'),
    );
    while (saver.accessRequests == 0) {
      await Future<void>.delayed(const Duration(milliseconds: 5));
    }
    expect(order, isEmpty, reason: 'still waiting for the permission prompt');

    saver.accessGate!.complete();
    final result = await pending;

    expect(result.status, PhotosSendCopyStatus.saved);
    expect(order, ['committing:0'], reason: 'before the library was asked');
    expect(saver.accessRequests, 1);
  });

  test('save_cancelled_during_the_permission_prompt_saves_nothing', () async {
    final transfer = ThumbnailTransfer();
    saver.accessGate = Completer<void>();
    var committing = 0;
    final pending = service.save(
      client: clientOver((_) async => ok(_jpegWithMetadata())),
      assetId: _assetId,
      transfer: transfer,
      isCurrent: () => true,
      onCommitting: () => committing++,
    );
    while (saver.accessRequests == 0) {
      await Future<void>.delayed(const Duration(milliseconds: 5));
    }

    transfer.cancel();
    saver.accessGate!.complete();
    final result = await pending;

    expect(result.status, PhotosSendCopyStatus.cancelled);
    expect(saver.saved, isEmpty);
    expect(committing, 0);
    expect(service.hasSaved(session, _assetId), isFalse);
    expect(leftoverFolders(), isEmpty);
  });

  test('save_for_an_account_that_changed_during_the_permission_prompt_saves_nothing', () async {
    var current = true;
    saver.accessGate = Completer<void>();
    final pending = save(
      clientOver((_) async => ok(_jpegWithMetadata())),
      isCurrent: () => current,
    );
    while (saver.accessRequests == 0) {
      await Future<void>.delayed(const Duration(milliseconds: 5));
    }

    current = false;
    saver.accessGate!.complete();
    final result = await pending;

    expect(result.status, PhotosSendCopyStatus.stale);
    expect(saver.saved, isEmpty);
    expect(leftoverFolders(), isEmpty);
  });

  test(
    'save_that_cannot_be_cancelled_once_handed_over_reports_what_landed',
    () async {
      final transfer = ThumbnailTransfer();
      saver.gate = Completer<void>();
      final pending = save(
        clientOver((_) async => ok(_jpegWithMetadata())),
        transfer: transfer,
        isCurrent: () => true,
      );
      while (saver.saved.isEmpty) {
        await Future<void>.delayed(const Duration(milliseconds: 5));
      }

      // The device is storing the copy; a cancel or a changed account now changes nothing.
      transfer.cancel();
      saver.gate!.complete();
      final result = await pending;

      expect(result.status, PhotosSendCopyStatus.saved);
      expect(service.hasSaved(session, _assetId), isTrue);
      expect(
        leftoverFolders(),
        isEmpty,
        reason: 'the file went only after the library read it',
      );
    },
  );

  test(
    'save_whose_answer_is_lost_after_handover_is_unconfirmed_not_failed',
    () async {
      saver.error = StateError('channel closed');

      final result = await save(
        clientOver((_) async => ok(_jpegWithMetadata())),
      );

      expect(result.status, PhotosSendCopyStatus.unconfirmed);
      expect(service.hasSaved(session, _assetId), isFalse);
      expect(leftoverFolders(), isEmpty);
    },
  );

  test('save_of_an_unknown_type_is_refused_not_renamed', () async {
    final result = await save(
      clientOver((_) async => ok(List<int>.filled(100, 7))),
    );

    expect(result.status, PhotosSendCopyStatus.unsupported);
    expect(saver.saved, isEmpty);
    expect(leftoverFolders(), isEmpty);
  });

  test('save_without_a_photo_library_saver_saves_nothing', () async {
    service = PhotosSendCopyService(
      sharer: sharer,
      tempRoot: () async => root,
      sweepsShareCache: false,
    );

    final result = await save(clientOver((_) async => ok(_jpegWithMetadata())));

    expect(result.status, PhotosSendCopyStatus.unsupported);
    expect(leftoverFolders(), isEmpty);
  });

  test('save_of_a_missing_original_saves_nothing_and_never_falls_back', () async {
    final result = await save(
      clientOver(
        (_) async => http.StreamedResponse(
          Stream.value(
            utf8.encode(
              '{"type":"urn:stube:problem:not-found","title":"x","status":404}',
            ),
          ),
          404,
          headers: {'content-type': 'application/problem+json'},
        ),
      ),
    );

    expect(result.status, PhotosSendCopyStatus.unavailable);
    expect(requests, hasLength(1), reason: 'no preview and no retry');
    expect(saver.saved, isEmpty);
  });

  test(
    'save_cancelled_while_fetching_saves_nothing_and_deletes_the_file',
    () async {
      final body = StreamController<List<int>>();
      addTearDown(() => unawaited(body.close()));
      final transfer = ThumbnailTransfer();
      body.add(_jpegWithMetadata().sublist(0, 200));

      final pending = save(
        clientOver((_) async => http.StreamedResponse(body.stream, 200)),
        transfer: transfer,
      );
      while (requests.isEmpty) {
        await Future<void>.delayed(const Duration(milliseconds: 5));
      }
      await Future<void>.delayed(const Duration(milliseconds: 50));
      transfer.cancel();
      final result = await pending.timeout(const Duration(seconds: 5));

      expect(result.status, PhotosSendCopyStatus.cancelled);
      expect(saver.saved, isEmpty);
      expect(leftoverFolders(), isEmpty);
    },
  );

  test('save_for_a_changed_account_saves_nothing', () async {
    var current = true;

    final result = await save(
      clientOver((_) async {
        current = false;
        return ok(_jpegWithMetadata());
      }),
      isCurrent: () => current,
    );

    expect(result.status, PhotosSendCopyStatus.stale);
    expect(saver.saved, isEmpty);
    expect(leftoverFolders(), isEmpty);
  });
}
