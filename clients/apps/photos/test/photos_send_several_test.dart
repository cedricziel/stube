import 'dart:async';
import 'dart:io';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/stube_photos.dart';

import 'support/jpeg_fixtures.dart';
import 'support/send_copy_fixture.dart';

String _uuid(int n) => '018f0f3e-8b2a-7c11-9a4d-${'$n'.padLeft(12, '0')}';
String _id(int n) => 'stube:photos:asset:${_uuid(n)}';

PhotosSendItem _photo(int n) => PhotosSendItem(assetId: _id(n));
PhotosSendItem _video(int n) => PhotosSendItem(assetId: _id(n), video: true);

final _mp4 = [0, 0, 0, 24, ...'ftypisom'.codeUnits, 0, 0, 0, 0, 1, 2, 3];
final _png = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 1, 2, 3, 4];

void main() {
  late Directory work;
  late Directory root;
  late AccountSession session;
  late FakeSharer sharer;
  late PhotosSendCopyService service;
  late List<String> paths;

  setUp(() async {
    work = await Directory.systemTemp.createTemp('photos-send-several');
    root = Directory('${work.path}/tmp')..createSync();
    session = await sendCopySession(
      Directory('${work.path}/locks')..createSync(),
    );
    sharer = FakeSharer();
    service = PhotosSendCopyService(
      sharer: sharer,
      tempRoot: () async => root,
      sweepsShareCache: false,
      maxTotalBytes: 10000,
    );
    paths = [];
  });

  tearDown(() => work.delete(recursive: true));

  /// Serves [bodies] by asset number; a missing one is 404.
  OwnerAlbumContentsClient serving(Map<int, List<int>> bodies) =>
      OwnerAlbumContentsClient(
        session: session,
        httpClient: MockClient.streaming((request, _) async {
          paths.add(request.url.path);
          for (final MapEntry(key: n, value: bytes) in bodies.entries) {
            if (request.url.path.contains(_uuid(n))) {
              return http.StreamedResponse(Stream.value(bytes), 200);
            }
          }
          return http.StreamedResponse(
            Stream.value(
              '{"type":"urn:stube:problem:not-found","title":"Gone",'
                      '"status":404}'
                  .codeUnits,
            ),
            404,
            headers: {'content-type': 'application/problem+json'},
          );
        }),
        isCurrent: () => true,
        onAuthenticationFailure: (_) async {},
        endSessionOnAuthenticationFailure: false,
      );

  Future<PhotosSendSeveralResult> send(
    OwnerAlbumContentsClient client,
    List<PhotosSendItem> items, {
    ThumbnailTransfer? transfer,
    bool Function()? isCurrent,
    bool preview = false,
    bool removeMetadata = false,
    void Function(int, int)? onProgress,
    Future<bool> Function(int, int)? onPartial,
  }) => service.sendSeveral(
    client: client,
    items: items,
    transfer: transfer ?? ThumbnailTransfer(),
    isCurrent: isCurrent ?? () => true,
    preview: preview,
    removeMetadata: removeMetadata,
    onProgress: onProgress,
    onPartial: onPartial,
  );

  void expectNothingLeft() =>
      expect(Directory('${root.path}/stube-send-copy').listSync(), isEmpty);

  test('one sheet is offered every original, numbered, in order', () async {
    final progress = <(int, int)>[];

    final result = await send(serving({1: jpegBaseline420, 2: _png, 3: _mp4}), [
      _photo(1),
      _photo(2),
      _video(3),
    ], onProgress: (done, total) => progress.add((done, total)));

    expect(result.status, PhotosSendCopyStatus.shared);
    expect(result.failed, isEmpty);
    final files = sharer.sheets.single;
    expect(files.map((f) => f.file.name), [
      'Photo 1.jpg',
      'Photo 2.png',
      'Video 3.mp4',
    ]);
    expect(files.map((f) => f.bytes), [jpegBaseline420, _png, _mp4]);
    expect(progress, [(0, 3), (1, 3), (2, 3), (3, 3)]);
    expectNothingLeft();
  });

  test('a preview is asked for photos, and a video goes as it is', () async {
    await send(serving({1: jpegBaseline420, 2: _mp4}), [
      _photo(1),
      _video(2),
    ], preview: true);

    expect(paths, [
      '/api/photos/v1/assets/${_uuid(1)}/thumbnail/preview',
      '/api/photos/v1/assets/${_uuid(2)}/original',
    ]);
  });

  test('more than fifty asks for nothing', () async {
    final result = await send(serving({}), [
      for (var n = 1; n <= 51; n++) _photo(n),
    ]);

    expect(result.status, PhotosSendCopyStatus.tooMany);
    expect(paths, isEmpty);
    expect(sharer.sheets, isEmpty);
  });

  test('the limit is for all of them together', () async {
    final big = Uint8List.fromList([...jpegBaseline420, ...Uint8List(6000)]);

    final result = await send(serving({1: big, 2: big, 3: big}), [
      _photo(1),
      _photo(2),
      _photo(3),
    ]);

    expect(result.status, PhotosSendCopyStatus.tooLarge);
    expect(paths, hasLength(2));
    expect(sharer.sheets, isEmpty);
    expectNothingLeft();
  });

  test('the ready ones are shared after asking, the rest reported', () async {
    final asked = <(int, int)>[];

    final result = await send(
      serving({1: jpegBaseline420, 3: _png}),
      [_photo(1), _photo(2), _photo(3)],
      onPartial: (ready, total) async {
        asked.add((ready, total));
        return true;
      },
    );

    expect(asked, [(2, 3)]);
    expect(result.status, PhotosSendCopyStatus.shared);
    expect(result.failed, [_id(2)]);
    expect(sharer.sheets.single.map((f) => f.file.name), [
      'Photo 1.jpg',
      'Photo 3.png',
    ]);
    expectNothingLeft();
  });

  test('declining the ready ones shares nothing', () async {
    final result = await send(serving({1: jpegBaseline420}), [
      _photo(1),
      _photo(2),
    ], onPartial: (_, _) async => false);

    expect(result.status, PhotosSendCopyStatus.cancelled);
    expect(result.failed, [_id(2)]);
    expect(sharer.sheets, isEmpty);
    expectNothingLeft();
  });

  test('cancelling while asked shares nothing', () async {
    final transfer = ThumbnailTransfer();

    final result = await send(
      serving({1: jpegBaseline420}),
      [_photo(1), _photo(2)],
      transfer: transfer,
      onPartial: (_, _) {
        transfer.cancel();
        return Completer<bool>().future;
      },
    );

    expect(result.status, PhotosSendCopyStatus.cancelled);
    expectNothingLeft();
  });

  test('when none can be fetched nothing is asked', () async {
    final result = await send(serving({}), [_photo(1), _photo(2)]);

    expect(result.status, PhotosSendCopyStatus.unavailable);
    expect(result.failed, [_id(1), _id(2)]);
    expectNothingLeft();
  });

  test('a changed account stops the run', () async {
    var current = true;

    final result = await send(
      serving({1: jpegBaseline420, 2: _png}),
      [_photo(1), _photo(2)],
      isCurrent: () => current,
      onProgress: (done, _) => current = done == 0,
    );

    expect(result.status, PhotosSendCopyStatus.stale);
    expect(sharer.sheets, isEmpty);
    expectNothingLeft();
  });

  test('without metadata, one that cannot be cleaned stops all', () async {
    final result = await send(serving({1: jpegBaseline420, 2: _png, 3: _mp4}), [
      _photo(1),
      _photo(2),
      _video(3),
    ], removeMetadata: true);

    expect(result.status, PhotosSendCopyStatus.metadataNotRemoved);
    expect(result.failed, [_id(2), _id(3)]);
    expect(sharer.sheets, isEmpty);
    expectNothingLeft();
  });

  test('without metadata, every JPEG is rewritten and numbered', () async {
    final result = await send(
      serving({1: jpegBaseline420, 2: jpegBaseline444}),
      [_photo(1), _photo(2)],
      removeMetadata: true,
    );

    expect(result.status, PhotosSendCopyStatus.shared);
    expect(sharer.sheets.single.map((f) => f.file.name), [
      'Photo 1.jpg',
      'Photo 2.jpg',
    ]);
    expectNothingLeft();
  });

  test('a sweep also clears numbered copies in the plugin cache', () async {
    service = PhotosSendCopyService(
      sharer: sharer,
      tempRoot: () async => root,
      sweepsShareCache: true,
    );
    final cache = Directory('${root.path}/share_plus')..createSync();
    final ours = File('${cache.path}/Photo 12.jpg')..writeAsStringSync('x');
    final other = File('${cache.path}/Photo of us.jpg')..writeAsStringSync('x');

    await service.sweep(age: Duration.zero - const Duration(minutes: 1));

    expect(ours.existsSync(), isFalse);
    expect(other.existsSync(), isTrue);
  });
}
