import 'dart:async';
import 'dart:io';
import 'dart:typed_data';
import 'dart:ui' show Rect;

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/stube_photos.dart';

import 'support/jpeg_metadata_fixture.dart';
import 'support/send_copy_fixture.dart';

const _assetId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-000000000001';

/// A share sheet that also records what was in the send's folder the moment it opened.
class _InspectingSharer extends FakeSharer {
  final folders = <List<String>>[];

  @override
  Future<PhotosCopyShareOutcome> share(PhotosCopyFile file, {Rect? origin}) {
    var send = File(file.path).parent;
    while (send.parent.path.split('/').last != 'stube-send-copy') {
      send = send.parent;
    }
    folders.add([
      for (final e in send.listSync(recursive: true))
        if (e is File) e.path.substring(send.path.length + 1),
    ]);
    return super.share(file, origin: origin);
  }
}

void main() {
  late Directory work;
  late Directory root;
  late AccountSession session;
  late _InspectingSharer sharer;
  late PhotosSendCopyService service;
  late List<http.BaseRequest> requests;

  setUp(() async {
    work = await Directory.systemTemp.createTemp('photos-remove-metadata');
    root = Directory('${work.path}/tmp')..createSync();
    session = await sendCopySession(
      Directory('${work.path}/locks')..createSync(),
    );
    sharer = _InspectingSharer();
    service = PhotosSendCopyService(
      sharer: sharer,
      tempRoot: () async => root,
      sweepsShareCache: false,
      teardownWait: const Duration(milliseconds: 100),
    );
    requests = [];
  });

  tearDown(() => work.delete(recursive: true));

  OwnerAlbumContentsClient clientOver(List<int> bytes) =>
      OwnerAlbumContentsClient(
        session: session,
        httpClient: MockClient.streaming((request, body) async {
          requests.add(request);
          return http.StreamedResponse(Stream.value(bytes), 200);
        }),
        isCurrent: () => true,
        onAuthenticationFailure: (_) async {},
        endSessionOnAuthenticationFailure: false,
      );

  Future<PhotosSendCopyResult> send(
    List<int> bytes, {
    bool removeMetadata = true,
    bool Function()? isCurrent,
    ThumbnailTransfer? transfer,
  }) => service.send(
    client: clientOver(bytes),
    assetId: _assetId,
    transfer: transfer ?? ThumbnailTransfer(),
    isCurrent: isCurrent ?? () => true,
    removeMetadata: removeMetadata,
  );

  List<String> leftoverFiles() =>
      leftovers(Directory('${root.path}/stube-send-copy'));

  group('send copy without metadata', () {
    test('by default the original is shared byte for byte', () async {
      final original = leaky(jpegBaseline420, orientation: 6);

      final result = await send(original, removeMetadata: false);

      expect(result.status, PhotosSendCopyStatus.shared);
      expect(sharer.shared.single.bytes, original);
      expect(sharer.folders.single, ['Photo.jpg']);
    });

    test(
      'a rewritten JPEG is shared, and the original is gone when it opens',
      () async {
        final original = leaky(jpegBaseline420, orientation: 6);
        expect(leaks(original), isNotEmpty);

        final result = await send(original);

        expect(result.status, PhotosSendCopyStatus.shared);
        final offered = sharer.shared.single;
        expect(leaks(Uint8List.fromList(offered.bytes)), isEmpty);
        expect(exifOrientationOf(Uint8List.fromList(offered.bytes)), 6);
        expect(offered.file.name, 'Photo.jpg');
        expect(offered.file.mimeType, 'image/jpeg');
        expect(
          sharer.folders.single,
          ['private/Photo.jpg'],
          reason: 'the downloaded original was deleted before the sheet opened',
        );
        expect(requests, hasLength(1));
        expect(requests.single.url.path, endsWith('/original'));
        expect(leftoverFiles(), isEmpty);
      },
    );

    test('a photo that is not a JPEG is not sent, and the original is not sent in its place', () async {
      final png = [
        0x89,
        0x50,
        0x4e,
        0x47,
        0x0d,
        0x0a,
        0x1a,
        0x0a,
        ...List.filled(64, 7),
      ];

      final result = await send(png);

      expect(result.status, PhotosSendCopyStatus.metadataNotRemoved);
      expect(sharer.shared, isEmpty);
      expect(leftoverFiles(), isEmpty);
    });

    test('a bytestream of no known type is refused too', () async {
      final result = await send(List.filled(300, 9));

      expect(result.status, PhotosSendCopyStatus.metadataNotRemoved);
      expect(sharer.shared, isEmpty);
    });

    test('a JPEG the remover refuses is not sent', () async {
      final refused = <String, Uint8List>{
        'trailer': Uint8List.fromList([...leaky(jpegBaseline420), 1, 2, 3, 4]),
        'MPF': insertAfterFirstSegment(jpegBaseline420, [mpfSegment()]),
        'two EXIF blocks': insertAfterFirstSegment(jpegBaseline420, [
          exifSegment(),
          exifSegment(),
        ]),
        'unknown colour profile': insertAfterFirstSegment(jpegBaseline420, [
          segment(0xe2, [
            ...'ICC_PROFILE\u0000'.codeUnits,
            1,
            1,
            ...syntheticIccProfile,
          ]),
        ]),
        'truncated': leaky(jpegBaseline420).sublist(0, 400),
      };
      for (final entry in refused.entries) {
        final result = await send(entry.value);

        expect(
          result.status,
          PhotosSendCopyStatus.metadataNotRemoved,
          reason: entry.key,
        );
        expect(sharer.shared, isEmpty, reason: entry.key);
        expect(leftoverFiles(), isEmpty, reason: entry.key);
      }
    });

    test(
      'a change at any moment shares nothing, or a file without metadata',
      () async {
        final original = leaky(jpegProgressive, orientation: 3);
        var sharedClean = 0;
        for (var calls = 1; calls < 160; calls++) {
          sharer.shared.clear();
          var seen = 0;
          final result = await send(original, isCurrent: () => ++seen <= calls);

          if (sharer.shared.isEmpty) {
            // Which status names the interruption depends on which check saw it first; what
            // matters is that nothing was offered and the send did not claim to finish.
            expect(
              result.status,
              isNot(
                anyOf(
                  PhotosSendCopyStatus.shared,
                  PhotosSendCopyStatus.dismissed,
                  PhotosSendCopyStatus.unconfirmed,
                ),
              ),
              reason: 'after $calls checks',
            );
          } else {
            sharedClean++;
            expect(
              leaks(Uint8List.fromList(sharer.shared.single.bytes)),
              isEmpty,
              reason: 'after $calls checks',
            );
          }
          expect(leftoverFiles(), isEmpty, reason: 'after $calls checks');
        }
        expect(sharedClean, greaterThan(0));
      },
    );

    test(
      'a change right after the original was deleted shares nothing',
      () async {
        bool originalGone() {
          final base = Directory('${root.path}/stube-send-copy');
          if (!base.existsSync()) return false;
          return base.listSync().whereType<Directory>().any(
            (send) =>
                File('${send.path}/private/Photo.jpg').existsSync() &&
                !File('${send.path}/Photo.jpg').existsSync(),
          );
        }

        final result = await send(
          leaky(jpegBaseline420),
          isCurrent: () => !originalGone(),
        );

        expect(result.status, PhotosSendCopyStatus.stale);
        expect(sharer.shared, isEmpty);
        expect(leftoverFiles(), isEmpty);
      },
    );

    test('cancelling while the file is rewritten shares nothing', () async {
      final transfer = ThumbnailTransfer();
      var seen = 0;
      final result = await send(
        leaky(jpegProgressive),
        transfer: transfer,
        isCurrent: () {
          if (++seen == 8) transfer.cancel();
          return true;
        },
      );

      expect(result.status, PhotosSendCopyStatus.cancelled);
      expect(sharer.shared, isEmpty);
      expect(leftoverFiles(), isEmpty);
    });

    test('a share sheet that is dismissed leaves nothing behind', () async {
      sharer.outcome = PhotosCopyShareOutcome.dismissed;

      final result = await send(leaky(jpegBaseline420));

      expect(result.status, PhotosSendCopyStatus.dismissed);
      expect(leftoverFiles(), isEmpty);
    });
  });
}
