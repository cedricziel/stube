import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:math';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/stube_photos.dart';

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

  List<int> mp4(String brand, [int extra = 64]) => [
    0,
    0,
    0,
    24,
    ...ascii.encode('ftyp$brand'),
    for (var i = 0; i < extra; i++) i % 251,
  ];

  test('a video is sent and saved as a video, byte for byte', () async {
    final saver = FakeSaver();
    service = PhotosSendCopyService(
      sharer: sharer,
      saver: saver,
      tempRoot: () async => root,
      sweepsShareCache: false,
    );
    for (final (brand, mime, name) in [
      ('isom', 'video/mp4', 'Video.mp4'),
      ('mp42', 'video/mp4', 'Video.mp4'),
      ('qt  ', 'video/quicktime', 'Video.mov'),
    ]) {
      final bytes = mp4(brand);
      final client = clientOver((_) async => ok(bytes));

      sharer.shared.clear();
      expect((await send(client)).status, PhotosSendCopyStatus.shared);
      expect(sharer.shared.single.file.mimeType, mime, reason: brand);
      expect(sharer.shared.single.file.name, name, reason: brand);

      saver.saved.clear();
      final saved = await service.save(
        client: client,
        assetId: _assetId,
        transfer: ThumbnailTransfer(),
        isCurrent: () => true,
      );
      expect(saved.status, PhotosSendCopyStatus.saved, reason: brand);
      expect(saver.saved.single.file.mimeType, mime, reason: brand);
      expect(saver.saved.single.bytes, bytes, reason: brand);
    }
  });

  test('a video may be larger than a photo, up to its own limit', () async {
    service = PhotosSendCopyService(
      sharer: sharer,
      tempRoot: () async => root,
      sweepsShareCache: false,
      maxBytes: 100,
      maxVideoBytes: 1000,
    );
    Future<PhotosSendCopyStatus> of(List<int> bytes) async =>
        (await send(clientOver((_) async => ok(bytes)))).status;

    expect(await of(mp4('isom', 500)), PhotosSendCopyStatus.shared);
    expect(await of(mp4('isom', 2000)), PhotosSendCopyStatus.tooLarge);
    expect(await of(_jpegWithMetadata(500)), PhotosSendCopyStatus.tooLarge);
  });

  test('any file the library calls a video has the video limit', () async {
    service = PhotosSendCopyService(
      sharer: sharer,
      tempRoot: () async => root,
      sweepsShareCache: false,
      maxBytes: 100,
      maxVideoBytes: 1000,
    );
    final unknown = List.filled(500, 7);

    final result = await service.send(
      client: clientOver((_) async => ok(unknown)),
      assetId: _assetId,
      transfer: ThumbnailTransfer(),
      isCurrent: () => true,
      video: true,
    );

    expect(result.status, PhotosSendCopyStatus.shared);
    expect(sharer.shared.single.bytes, unknown);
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

  test(
    'send_copy_unknown_sheet_result_is_not_claimed_as_shared_or_dismissed',
    () async {
      sharer.outcome = PhotosCopyShareOutcome.unknown;

      final result = await send(
        clientOver((_) async => ok(_jpegWithMetadata())),
      );

      expect(result.status, PhotosSendCopyStatus.unconfirmed);
      expect(File(sharer.shared.single.file.path).existsSync(), isFalse);
    },
  );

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

  group('interruptions and stalls', () {
    PhotosSendCopyService quick({
      Future<Directory> Function()? tempRoot,
      bool sweepsShareCache = false,
      Random? random,
    }) => PhotosSendCopyService(
      sharer: sharer,
      tempRoot: tempRoot ?? () async => root,
      sweepsShareCache: sweepsShareCache,
      teardownWait: const Duration(milliseconds: 100),
      random: random,
    );

    OwnerAlbumContentsClient rawOver(Stream<List<int>> body) =>
        _RawBodyClient(session, body);

    Future<PhotosSendCopyResult> run(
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
      'send_copy_account_changed_during_temp_setup_makes_no_request',
      () async {
        var current = true;
        service = quick(
          tempRoot: () async {
            await Future<void>.delayed(const Duration(milliseconds: 20));
            current = false;
            return root;
          },
        );

        final result = await run(
          clientOver((_) async => ok(_jpegWithMetadata())),
          isCurrent: () => current,
        );

        expect(result.status, PhotosSendCopyStatus.stale);
        expect(requests, isEmpty);
        expect(sharer.shared, isEmpty);
        expect(Directory('${root.path}/stube-send-copy').listSync(), isEmpty);
      },
    );

    test('send_copy_cancelled_during_temp_setup_makes_no_request', () async {
      final transfer = ThumbnailTransfer();
      service = quick(
        tempRoot: () async {
          await Future<void>.delayed(const Duration(milliseconds: 20));
          transfer.cancel();
          return root;
        },
      );

      final result = await run(
        clientOver((_) async => ok(_jpegWithMetadata())),
        transfer: transfer,
      );

      expect(result.status, PhotosSendCopyStatus.cancelled);
      expect(requests, isEmpty);
      expect(sharer.shared, isEmpty);
      expect(Directory('${root.path}/stube-send-copy').listSync(), isEmpty);
    });

    test(
      'send_copy_stale_or_cancelled_before_it_starts_touches_nothing',
      () async {
        var touched = false;
        service = quick(
          tempRoot: () async {
            touched = true;
            return root;
          },
        );

        final stale = await run(
          clientOver((_) async => ok(_jpegWithMetadata())),
          isCurrent: () => false,
        );
        final cancelled = await run(
          clientOver((_) async => ok(_jpegWithMetadata())),
          transfer: ThumbnailTransfer()..cancel(),
        );

        expect(stale.status, PhotosSendCopyStatus.stale);
        expect(cancelled.status, PhotosSendCopyStatus.cancelled);
        expect(touched, isFalse);
        expect(requests, isEmpty);
      },
    );

    test(
      'send_copy_write_error_with_a_stalled_body_fails_promptly_and_cleans_up',
      () async {
        // The copy's own path is a directory, so the file cannot be opened for writing.
        Directory('${root.path}/stube-send-copy/0000000000000000/Photo.jpg')
            .createSync(recursive: true);
        service = quick(random: _ZeroRandom());
        final body = StreamController<List<int>>();
        addTearDown(() => unawaited(body.close()));
        body.add(_jpegWithMetadata());

        final clock = Stopwatch()..start();
        final result = await run(rawOver(body.stream))
            .timeout(const Duration(seconds: 5));

        expect(result.status, PhotosSendCopyStatus.failed);
        expect(clock.elapsed, lessThan(const Duration(seconds: 3)));
        expect(sharer.shared, isEmpty);
        expect(Directory('${root.path}/stube-send-copy').listSync(), isEmpty);
      },
    );

    test(
      'send_copy_cancel_does_not_wait_for_a_body_whose_cancellation_never_ends',
      () async {
        service = quick();
        final stuck = Completer<void>();
        final body = StreamController<List<int>>(onCancel: () => stuck.future);
        addTearDown(() => unawaited(body.close()));
        final transfer = ThumbnailTransfer();
        body.add(_jpegWithMetadata().sublist(0, 100));

        final clock = Stopwatch()..start();
        final pending = run(rawOver(body.stream), transfer: transfer);
        await Future<void>.delayed(const Duration(milliseconds: 100));
        transfer.cancel();
        final result = await pending.timeout(const Duration(seconds: 5));

        expect(result.status, PhotosSendCopyStatus.cancelled);
        expect(clock.elapsed, lessThan(const Duration(seconds: 3)));
        expect(sharer.shared, isEmpty);
        expect(Directory('${root.path}/stube-send-copy').listSync(), isEmpty);
        stuck.complete();
      },
    );

    test(
      'send_copy_keeps_its_own_copy_of_a_buffer_the_source_reuses',
      () async {
        // A source that overwrites one buffer as soon as the reader asks for the next chunk.
        Stream<List<int>> reusing() async* {
          final buffer = Uint8List(64);
          for (var i = 0; i < 6; i++) {
            buffer.fillRange(0, buffer.length, i + 1);
            if (i == 0) buffer.setRange(0, 3, [0xFF, 0xD8, 0xFF]);
            yield buffer;
            buffer.fillRange(0, buffer.length, 0xEE);
          }
        }

        final result = await run(rawOver(reusing()));

        expect(result.status, PhotosSendCopyStatus.shared);
        final bytes = sharer.shared.single.bytes;
        expect(bytes, hasLength(6 * 64));
        expect(bytes.sublist(0, 3), [0xFF, 0xD8, 0xFF]);
        for (var i = 1; i < 6; i++) {
          expect(
            bytes.sublist(i * 64, (i + 1) * 64),
            List<int>.filled(64, i + 1),
            reason: 'chunk ${i + 1} is as the source sent it',
          );
        }
      },
    );

    test(
      'send_copy_keeps_its_own_copy_of_small_chunks_before_the_type_is_known',
      () async {
        Stream<List<int>> reusing() async* {
          final buffer = Uint8List(10);
          for (var i = 0; i < 5; i++) {
            buffer.fillRange(0, buffer.length, i + 1);
            if (i == 0) buffer.setRange(0, 3, [0xFF, 0xD8, 0xFF]);
            yield buffer;
            buffer.fillRange(0, buffer.length, 0xEE);
          }
        }

        final result = await run(rawOver(reusing()));

        expect(result.status, PhotosSendCopyStatus.shared);
        final bytes = sharer.shared.single.bytes;
        expect(bytes, hasLength(50));
        for (var i = 1; i < 5; i++) {
          expect(
            bytes.sublist(i * 10, (i + 1) * 10),
            List<int>.filled(10, i + 1),
          );
        }
      },
    );

    test(
      'send_copy_sweep_removes_only_this_features_files_from_the_share_cache',
      () async {
        final plugin = Directory('${root.path}/share_plus')..createSync();
        final old = DateTime.now().subtract(const Duration(hours: 2));
        File file(String name) => File('${plugin.path}/$name')
          ..writeAsBytesSync([1])
          ..setLastModifiedSync(old);
        final ours = file('Photo.jpg');
        final oursUnknown = file('Photo');
        final foreign = file('report.pdf');
        final lookalike = file('Photo.jpg.bak');
        final fresh = File('${plugin.path}/Photo.png')..writeAsBytesSync([1]);
        final folder = Directory('${plugin.path}/Photo.heic')..createSync();
        File('${folder.path}/inside.bin').writeAsBytesSync([1]);
        service = quick(sweepsShareCache: true);

        await service.sweep();

        expect(ours.existsSync(), isFalse);
        expect(oursUnknown.existsSync(), isFalse);
        expect(foreign.existsSync(), isTrue);
        expect(lookalike.existsSync(), isTrue);
        expect(fresh.existsSync(), isTrue);
        expect(folder.existsSync(), isTrue);
        expect(File('${folder.path}/inside.bin').existsSync(), isTrue);
      },
    );

    test('send_copy_sweep_never_follows_a_symbolic_link', () async {
      final outside = Directory('${work.path}/outside')..createSync();
      final precious = File('${outside.path}/precious.jpg')
        ..writeAsBytesSync([7]);
      precious.setLastModifiedSync(
        DateTime.now().subtract(const Duration(hours: 2)),
      );
      final plugin = Directory('${root.path}/share_plus')..createSync();
      final cacheLink = Link('${plugin.path}/Photo.jpg')
        ..createSync(precious.path);
      final own = Directory('${root.path}/stube-send-copy')..createSync();
      final folderLink = Link('${own.path}/left-behind')
        ..createSync(outside.path);
      service = quick(sweepsShareCache: true);

      await service.sweep(age: Duration.zero);

      expect(precious.existsSync(), isTrue);
      expect(outside.existsSync(), isTrue);
      expect(
        cacheLink.existsSync(),
        isTrue,
        reason: 'the plugin cache is left alone',
      );
      expect(
        FileSystemEntity.typeSync(folderLink.path, followLinks: false),
        FileSystemEntityType.notFound,
        reason: 'only the link itself is removed from this feature\'s folder',
      );
    });

    test(
      'send_copy_sweep_ignores_a_feature_folder_that_is_a_symbolic_link',
      () async {
        final outside = Directory('${work.path}/outside')..createSync();
        final precious = File('${outside.path}/precious.jpg')
          ..writeAsBytesSync([7]);
        Link('${root.path}/stube-send-copy').createSync(outside.path);

        await service.sweep(age: Duration.zero);

        expect(precious.existsSync(), isTrue);
      },
    );

    test(
      'send_copy_refuses_a_feature_folder_that_is_a_symbolic_link',
      () async {
        final outside = Directory('${work.path}/outside')..createSync();
        File('${outside.path}/sentinel.txt').writeAsStringSync('keep');
        final link = Link('${root.path}/stube-send-copy')
          ..createSync(outside.path);

        final result = await run(
          clientOver((_) async => ok(_jpegWithMetadata())),
        );

        expect(result.status, PhotosSendCopyStatus.failed);
        expect(requests, isEmpty);
        expect(sharer.shared, isEmpty);
        expect(
          [for (final e in outside.listSync()) e.uri.pathSegments.last],
          ['sentinel.txt'],
        );
        expect(File('${outside.path}/sentinel.txt').readAsStringSync(), 'keep');
        expect(link.existsSync(), isTrue);
      },
    );

    test('send_copy_refuses_a_feature_folder_that_is_a_file', () async {
      File('${root.path}/stube-send-copy').writeAsStringSync('not a folder');

      final result = await run(
        clientOver((_) async => ok(_jpegWithMetadata())),
      );

      expect(result.status, PhotosSendCopyStatus.failed);
      expect(requests, isEmpty);
    });

    test('send_copy_cancel_during_a_held_flush_closes_the_file_once_after_it_settles', () async {
      final consumer = _HeldConsumer();
      service = PhotosSendCopyService(
        sharer: sharer,
        tempRoot: () async => root,
        sweepsShareCache: false,
        teardownWait: const Duration(milliseconds: 100),
        openForWrite: (_) => IOSink(consumer),
      );
      final body = StreamController<List<int>>();
      addTearDown(() => unawaited(body.close()));
      final transfer = ThumbnailTransfer();
      body.add(_jpegWithMetadata());
      // Enough that the periodic flush starts.
      body.add(Uint8List(1024 * 1024 + 1));

      final pending = run(rawOver(body.stream), transfer: transfer);
      await consumer.flushing.future.timeout(const Duration(seconds: 5));
      transfer.cancel();
      final result = await pending.timeout(const Duration(seconds: 5));

      expect(result.status, PhotosSendCopyStatus.cancelled);
      expect(sharer.shared, isEmpty);
      expect(
        consumer.closeCalls,
        0,
        reason: 'a held flush is not closed under',
      );

      consumer.release.complete();
      await Future<void>.delayed(const Duration(milliseconds: 100));

      expect(
        consumer.closeCalls,
        1,
        reason: 'one close, after the flush settled',
      );
      expect(Directory('${root.path}/stube-send-copy').listSync(), isEmpty);
    });
  });
}

class _ZeroRandom implements Random {
  @override
  bool nextBool() => false;

  @override
  double nextDouble() => 0;

  @override
  int nextInt(int max) => 0;
}

/// A client whose original is the given body, whatever the transfer does to it.
class _RawBodyClient extends OwnerAlbumContentsClient {
  _RawBodyClient(AccountSession session, this.body)
    : super(
        session: session,
        httpClient: MockClient((_) async => http.Response('', 500)),
        isCurrent: () => true,
        onAuthenticationFailure: (_) async {},
        endSessionOnAuthenticationFailure: false,
      );

  final Stream<List<int>> body;

  @override
  Future<Stream<List<int>>> getAssetOriginal({
    required String assetId,
    bool Function()? canSendRequest,
    bool Function()? isFresh,
    ThumbnailTransfer? transfer,
  }) async => body;
}

/// A file target whose flush stays open until [release] completes, and that counts closes.
class _HeldConsumer implements StreamConsumer<List<int>> {
  final flushing = Completer<void>();
  final release = Completer<void>();
  var closeCalls = 0;

  @override
  Future<void> addStream(Stream<List<int>> stream) async {
    // The stream ends when the sink is flushed or closed.
    await for (final chunk in stream) {
      if (chunk.length > 1024 * 1024 && !flushing.isCompleted) {
        flushing.complete();
      }
    }
    await release.future;
  }

  @override
  Future<void> close() async {
    closeCalls++;
  }
}
