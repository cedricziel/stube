import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:photos/photos_send_copy.dart';
import 'package:stube_core/stube_core.dart';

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

  test('save_twice_remembers_it_and_adds_a_second_copy_when_asked', () async {
    expect(service.hasSaved(_assetId), isFalse);

    await save(clientOver((_) async => ok(_jpegWithMetadata())));
    expect(service.hasSaved(_assetId), isTrue);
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
      expect(service.hasSaved(_assetId), isFalse);
      expect(leftoverFolders(), isEmpty);
    }
  });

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
