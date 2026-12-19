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

/// A JPEG that starts like one and carries bytes that look like metadata, so a copy that
/// re-encoded or stripped it would differ.
Uint8List _jpegWithMetadata([int extra = 4000]) => Uint8List.fromList([
  0xFF,
  0xD8,
  0xFF,
  0xE1,
  ...ascii.encode('Exif\u0000\u0000GPSLatitude=48.1;GPSLongitude=11.5'),
  for (var i = 0; i < extra; i++) i % 251,
  0xFF,
  0xD9,
]);

Map<String, String> get _problemHeaders => {
  'content-type': 'application/problem+json',
};

void main() {
  late Directory work;
  late Directory root;
  late AccountSession session;
  late FakeSharer sharer;
  late PhotosSendCopyService service;
  late List<http.BaseRequest> requests;

  setUp(() async {
    work = await Directory.systemTemp.createTemp('photos-send-copy');
    root = Directory('${work.path}/tmp')..createSync();
    session = await sendCopySession(
      Directory('${work.path}/locks')..createSync(),
    );
    sharer = FakeSharer();
    service = PhotosSendCopyService(
      sharer: sharer,
      tempRoot: () async => root,
      sweepsShareCache: false,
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

  Future<PhotosSendCopyResult> send(
    OwnerAlbumContentsClient client, {
    ThumbnailTransfer? transfer,
    bool Function()? isCurrent,
  }) => service.send(
    client: client,
    assetId: _assetId,
    transfer: transfer ?? ThumbnailTransfer(),
    isCurrent: isCurrent ?? () => true,
  );

  test(
    'send_copy_shares_the_original_bytes_exactly_and_deletes_the_temp_file',
    () async {
      final original = _jpegWithMetadata();

      final result = await send(clientOver((_) async => ok(original)));

      expect(result.status, PhotosSendCopyStatus.shared);
      expect(requests, hasLength(1));
      expect(requests.single.method, 'GET');
      expect(requests.single.url.path, '/api/photos/v1/assets/$_uuid/original');
      expect(requests.single.url.query, isEmpty);
      expect(
        requests.single.headers['authorization'],
        'Bearer access-SECRET-1',
      );
      expect(requests.single.headers, isNot(contains('range')));
      final offered = sharer.shared.single;
      expect(offered.bytes, original);
      expect(offered.file.mimeType, 'image/jpeg');
      expect(offered.file.name, 'Photo.jpg');
      expect(offered.file.path, startsWith(root.path));
      expect(File(offered.file.path).existsSync(), isFalse);
      expect(Directory('${root.path}/stube-send-copy').listSync(), isEmpty);
    },
  );

  test('send_copy_names_the_type_from_the_first_bytes', () async {
    List<int> ftyp(String brand) => [
      0,
      0,
      0,
      24,
      ...ascii.encode('ftyp$brand'),
      0,
      0,
      0,
      0,
      ...ascii.encode('mif1$brand'),
    ];
    final cases = <String, List<int>>{
      'image/png': [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 1, 2, 3, 4],
      'image/heic': ftyp('heic'),
      'image/avif': ftyp('avif'),
      'image/webp': [
        ...ascii.encode('RIFF'),
        1,
        0,
        0,
        0,
        ...ascii.encode('WEBP'),
        9,
        9,
      ],
      'image/gif': [...ascii.encode('GIF89a'), 1, 2, 3],
      'application/octet-stream': [1, 2, 3, 4, 5],
    };
    for (final entry in cases.entries) {
      sharer.shared.clear();
      final result = await send(clientOver((_) async => ok(entry.value)));
      expect(result.status, PhotosSendCopyStatus.shared, reason: entry.key);
      expect(sharer.shared.single.file.mimeType, entry.key);
      expect(sharer.shared.single.bytes, entry.value);
    }
  });

  test(
    'send_copy_streams_a_large_original_in_chunks_without_changing_it',
    () async {
      final original = _jpegWithMetadata(3 * 1024 * 1024);
      final chunks = [
        for (var i = 0; i < original.length; i += 64 * 1024)
          original.sublist(i, (i + 64 * 1024).clamp(0, original.length)),
      ];

      final result = await send(
        clientOver(
          (_) async => http.StreamedResponse(Stream.fromIterable(chunks), 200),
        ),
      );

      expect(result.status, PhotosSendCopyStatus.shared);
      expect(sharer.shared.single.bytes, original);
    },
  );

  test('send_copy_dismissed_sheet_still_deletes_the_temp_file', () async {
    sharer.outcome = PhotosCopyShareOutcome.dismissed;

    final result = await send(clientOver((_) async => ok(_jpegWithMetadata())));

    expect(result.status, PhotosSendCopyStatus.dismissed);
    expect(File(sharer.shared.single.file.path).existsSync(), isFalse);
  });

  test('send_copy_unknown_sheet_result_is_not_claimed_as_dismissed', () async {
    sharer.outcome = PhotosCopyShareOutcome.unknown;

    final result = await send(clientOver((_) async => ok(_jpegWithMetadata())));

    expect(result.status, PhotosSendCopyStatus.shared);
    expect(File(sharer.shared.single.file.path).existsSync(), isFalse);
  });

  test(
    'send_copy_sheet_error_is_a_failure_and_deletes_the_temp_file',
    () async {
      sharer.error = StateError('no share sheet');

      final result = await send(
        clientOver((_) async => ok(_jpegWithMetadata())),
      );

      expect(result.status, PhotosSendCopyStatus.failed);
      expect(File(sharer.shared.single.file.path).existsSync(), isFalse);
    },
  );

  test(
    'send_copy_never_falls_back_to_a_smaller_rendition_or_a_retry',
    () async {
      final denied = <int, String>{
        404: 'urn:stube:problem:not-found',
        403: 'urn:stube:problem:forbidden',
      };
      for (final entry in denied.entries) {
        requests.clear();
        final result = await send(
          clientOver(
            (_) async => http.StreamedResponse(
              Stream.value(
                utf8.encode(
                  jsonEncode({
                    'type': entry.value,
                    'title': 'No',
                    'status': entry.key,
                  }),
                ),
              ),
              entry.key,
              headers: _problemHeaders,
            ),
          ),
        );
        expect(result.status, PhotosSendCopyStatus.unavailable);
        expect(
          requests,
          hasLength(1),
          reason: 'one request, and none for a preview',
        );
        expect(requests.single.url.path, endsWith('/original'));
      }
      expect(sharer.shared, isEmpty);
      expect(leftovers(root).where((p) => p.contains('Photo')), isEmpty);
    },
  );

  test('send_copy_server_error_is_a_failure_and_nothing_is_shared', () async {
    final result = await send(
      clientOver(
        (_) async => http.StreamedResponse(
          Stream.value(
            utf8.encode(
              '{"type":"urn:stube:problem:internal","title":"x","status":500}',
            ),
          ),
          500,
          headers: _problemHeaders,
        ),
      ),
    );

    expect(result.status, PhotosSendCopyStatus.failed);
    expect(sharer.shared, isEmpty);
  });

  test('send_copy_unauthenticated_asks_the_account_to_sign_in', () async {
    final result = await send(
      clientOver(
        (_) async => http.StreamedResponse(
          Stream.value(
            utf8.encode(
              '{"type":"urn:stube:problem:unauthenticated","title":"Sign in","status":401}',
            ),
          ),
          401,
          headers: _problemHeaders,
        ),
      ),
    );

    expect(result.status, PhotosSendCopyStatus.signInRequired);
    expect(sharer.shared, isEmpty);
  });

  test('send_copy_network_failure_midway_shares_nothing_and_deletes_the_partial_file', () async {
    final body = StreamController<List<int>>();
    addTearDown(() => unawaited(body.close()));
    final pending = send(
      clientOver((_) async => http.StreamedResponse(body.stream, 200)),
    );
    body.add(_jpegWithMetadata(100));
    await Future<void>.delayed(const Duration(milliseconds: 50));
    body.addError(const SocketException('connection lost'));
    unawaited(body.close());

    expect((await pending).status, PhotosSendCopyStatus.failed);
    expect(sharer.shared, isEmpty);
    expect(Directory('${root.path}/stube-send-copy').listSync(), isEmpty);
  });

  test('send_copy_cancelled_while_fetching_shares_nothing_and_deletes_the_partial_file', () async {
    final body = StreamController<List<int>>();
    addTearDown(() => unawaited(body.close()));
    var bodyCancelled = false;
    body.onCancel = () => bodyCancelled = true;
    final transfer = ThumbnailTransfer();
    final pending = send(
      clientOver((_) async => http.StreamedResponse(body.stream, 200)),
      transfer: transfer,
    );
    body.add(_jpegWithMetadata(100));
    await Future<void>.delayed(const Duration(milliseconds: 50));

    transfer.cancel();

    expect((await pending).status, PhotosSendCopyStatus.cancelled);
    expect(sharer.shared, isEmpty);
    expect(bodyCancelled, isTrue);
    expect(Directory('${root.path}/stube-send-copy').listSync(), isEmpty);
  });

  test('send_copy_stops_when_the_account_or_photo_changed_mid_fetch', () async {
    final body = StreamController<List<int>>();
    addTearDown(() => unawaited(body.close()));
    var current = true;
    final pending = send(
      clientOver((_) async => http.StreamedResponse(body.stream, 200)),
      isCurrent: () => current,
    );
    body.add(_jpegWithMetadata(100));
    await Future<void>.delayed(const Duration(milliseconds: 50));
    current = false;
    body.add([1, 2, 3]);

    expect((await pending).status, PhotosSendCopyStatus.stale);
    expect(sharer.shared, isEmpty);
    expect(Directory('${root.path}/stube-send-copy').listSync(), isEmpty);
    unawaited(body.close());
  });

  test('send_copy_does_not_open_the_sheet_when_the_viewer_left_after_the_last_byte', () async {
    var reads = 0;
    final result = await send(
      clientOver((_) async => ok(_jpegWithMetadata())),
      isCurrent: () => ++reads < 2,
    );

    expect(result.status, PhotosSendCopyStatus.stale);
    expect(sharer.shared, isEmpty);
  });

  test(
    'send_copy_refuses_an_original_over_the_limit_and_stops_reading',
    () async {
      service = PhotosSendCopyService(
        sharer: sharer,
        tempRoot: () async => root,
        maxBytes: 1000,
        sweepsShareCache: false,
      );
      final body = StreamController<List<int>>();
      addTearDown(() => unawaited(body.close()));
      addTearDown(() => unawaited(body.close()));
      var bodyCancelled = false;
      body.onCancel = () => bodyCancelled = true;
      final pending = send(
        clientOver((_) async => http.StreamedResponse(body.stream, 200)),
      );
      body.add(_jpegWithMetadata(700));
      body.add(_jpegWithMetadata(700));

      expect((await pending).status, PhotosSendCopyStatus.tooLarge);
      expect(bodyCancelled, isTrue);
      expect(sharer.shared, isEmpty);
      expect(Directory('${root.path}/stube-send-copy').listSync(), isEmpty);
    },
  );

  test('send_copy_empty_original_is_a_failure', () async {
    final result = await send(clientOver((_) async => ok(const [])));

    expect(result.status, PhotosSendCopyStatus.failed);
    expect(sharer.shared, isEmpty);
  });

  test('send_copy_sweep_removes_only_old_leftovers', () async {
    final stale = Directory('${root.path}/stube-send-copy/old')
      ..createSync(recursive: true);
    File('${stale.path}/Photo.jpg').writeAsBytesSync([1]);
    await Future<void>.delayed(const Duration(milliseconds: 1100));
    final fresh = Directory('${root.path}/stube-send-copy/new')
      ..createSync(recursive: true);
    File('${fresh.path}/Photo.jpg').writeAsBytesSync([1]);

    await service.sweep(age: const Duration(milliseconds: 600));

    expect(stale.existsSync(), isFalse);
    expect(fresh.existsSync(), isTrue);
  });

  test('send_copy_sweep_clears_the_share_plugins_old_android_copy', () async {
    final plugin = Directory('${root.path}/share_plus')..createSync();
    final copy = File('${plugin.path}/Photo.jpg')..writeAsBytesSync([1]);
    copy.setLastModifiedSync(DateTime.now().subtract(const Duration(hours: 2)));
    service = PhotosSendCopyService(
      sharer: sharer,
      tempRoot: () async => root,
      sweepsShareCache: true,
    );

    await service.sweep();

    expect(copy.existsSync(), isFalse);
  });

  test('send_copy_sweep_leaves_the_share_cache_alone_off_android', () async {
    final plugin = Directory('${root.path}/share_plus')..createSync();
    final copy = File('${plugin.path}/Photo.jpg')..writeAsBytesSync([1]);
    copy.setLastModifiedSync(DateTime.now().subtract(const Duration(hours: 2)));

    await service.sweep();

    expect(copy.existsSync(), isTrue);
  });
}
