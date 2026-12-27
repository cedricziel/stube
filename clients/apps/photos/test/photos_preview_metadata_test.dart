import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/stube_photos.dart';

import 'support/send_copy_fixture.dart';
import 'support/webp_fixture.dart';

const _assetId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-000000000001';

/// A canvas header with [flags], 4 by 3.
List<int> _canvas(int flags) => [flags, 0, 0, 0, 3, 0, 0, 2, 0, 0];

void main() {
  late Directory work;
  late AccountSession session;
  late FakeSharer sharer;
  late PhotosSendCopyService service;

  setUp(() async {
    work = await Directory.systemTemp.createTemp('photos-preview-metadata');
    final root = Directory('${work.path}/tmp')..createSync();
    session = await sendCopySession(
      Directory('${work.path}/locks')..createSync(),
    );
    sharer = FakeSharer();
    service = PhotosSendCopyService(
      sharer: sharer,
      tempRoot: () async => root,
      sweepsShareCache: false,
    );
  });

  tearDown(() => work.delete(recursive: true));

  Future<PhotosSendCopyResult> sendPreview(List<int> bytes) => service.send(
    client: OwnerAlbumContentsClient(
      session: session,
      httpClient: MockClient((_) async => http.Response.bytes(bytes, 200)),
      isCurrent: () => true,
      onAuthenticationFailure: (_) async {},
      endSessionOnAuthenticationFailure: false,
    ),
    assetId: _assetId,
    transfer: ThumbnailTransfer(),
    isCurrent: () => true,
    preview: true,
  );

  test('a preview is shared without its EXIF and XMP', () async {
    // ICC (0x20), alpha (0x10), EXIF (0x08) and XMP (0x04).
    final tagged = webp([
      ('VP8X', _canvas(0x3c)),
      ('ICCP', ascii.encode('icc')),
      ('VP8 ', ascii.encode('picture')),
      ('EXIF', ascii.encode('where it was taken')),
      ('XMP ', ascii.encode('<x/>!')),
    ]);

    final result = await sendPreview(tagged);

    expect(result.status, PhotosSendCopyStatus.shared);
    expect(
      sharer.shared.single.bytes,
      webp([
        ('VP8X', _canvas(0x30)),
        ('ICCP', ascii.encode('icc')),
        ('VP8 ', ascii.encode('picture')),
      ]),
    );
  });

  test('bytes after the WebP file are not shared', () async {
    final plain = webp([('VP8 ', ascii.encode('picture!'))]);

    await sendPreview([...plain, ...ascii.encode('where it was taken')]);

    expect(sharer.shared.single.bytes, plain);
  });

  final whole = webp([('VP8 ', ascii.encode('picture!'))]);
  for (final (name, bytes) in [
    ('a JPEG', [0xFF, 0xD8, 0xFF, 0xE1, 1, 2, 3, 0xFF, 0xD9]),
    ('an AVIF', [0, 0, 0, 24, ...ascii.encode('ftypavif'), 0, 0, 0, 0]),
    ('a cut WebP', whole.sublist(0, whole.length - 1)),
    ('a chunk past the end', Uint8List.fromList(whole)..[16] = 200),
  ]) {
    test('$name as preview shares nothing', () async {
      final result = await sendPreview(bytes);

      expect(result.status, PhotosSendCopyStatus.unavailable);
      expect(sharer.shared, isEmpty);
    });
  }
}
