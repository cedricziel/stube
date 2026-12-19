import 'dart:io';
import 'dart:math';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:crypto/crypto.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:stube_photos/stube_photos.dart';

import 'support/jpeg_metadata_fixture.dart';

final _bases = <String, Uint8List>{
  'baseline 4:2:0': jpegBaseline420,
  'baseline 4:4:4': jpegBaseline444,
  'progressive': jpegProgressive,
  'grayscale': jpegGray,
};

final _profileDigest = sha256.convert(syntheticIccProfile).toString();

class _Out {
  const _Out(this.result, this.bytes);
  final PhotosJpegStripResult result;
  final Uint8List bytes;

  PhotosJpegStripped get stripped {
    expect(result, isA<PhotosJpegStripped>(), reason: '$result');
    return result as PhotosJpegStripped;
  }

  PhotosJpegRefusal get refusal {
    expect(result, isA<PhotosJpegRefused>(), reason: '$result');
    return (result as PhotosJpegRefused).reason;
  }
}

Future<_Out> _strip(
  Uint8List input, {
  Set<String>? profiles,
  bool Function()? interrupted,
  Future<void> Function(File target)? beforeVerify,
}) async {
  final folder = Directory.systemTemp.createTempSync('jpeg-strip');
  addTearDown(() => folder.deleteSync(recursive: true));
  final source = File('${folder.path}/in.jpg')..writeAsBytesSync(input);
  final target = File('${folder.path}/out.jpg');
  final result = await stripJpegFile(
    source: source,
    target: target,
    isInterrupted: interrupted ?? () => false,
    safeColorProfiles: profiles ?? photosSafeColorProfiles,
    beforeVerify: beforeVerify,
  );
  return _Out(
    result,
    target.existsSync() ? target.readAsBytesSync() : Uint8List(0),
  );
}

Future<({int width, int height, Uint8List rgba})> _decode(
  Uint8List bytes,
) async {
  final codec = await ui.instantiateImageCodec(bytes);
  final frame = await codec.getNextFrame();
  final image = frame.image;
  final data = (await image.toByteData(format: ui.ImageByteFormat.rawRgba))!;
  final result = (
    width: image.width,
    height: image.height,
    rgba: data.buffer.asUint8List(),
  );
  image.dispose();
  codec.dispose();
  return result;
}

int _find(Uint8List bytes, List<int> pattern, [int from = 0]) {
  for (var i = from; i <= bytes.length - pattern.length; i++) {
    var match = true;
    for (var j = 0; j < pattern.length; j++) {
      if (bytes[i + j] != pattern[j]) {
        match = false;
        break;
      }
    }
    if (match) return i;
  }
  return -1;
}

/// [jpeg] with [extra] inserted just before its first scan header.
Uint8List _beforeFirstScan(Uint8List jpeg, Uint8List extra) {
  final at = _find(jpeg, [0xff, 0xda]);
  return Uint8List.fromList([
    ...jpeg.sublist(0, at),
    ...extra,
    ...jpeg.sublist(at),
  ]);
}

/// [jpeg] with [extra] right after its first scan header's own segment, i.e. between scans.
Uint8List _afterFirstScanData(Uint8List jpeg, Uint8List extra) {
  final sos = _find(jpeg, [0xff, 0xda]);
  final next = _find(jpeg, [0xff, 0xda], sos + 2);
  expect(next, isNonNegative, reason: 'needs a second scan');
  return Uint8List.fromList([
    ...jpeg.sublist(0, next),
    ...extra,
    ...jpeg.sublist(next),
  ]);
}

Uint8List _iccSegments(Uint8List profile, {int parts = 1, int? total}) {
  final size = (profile.length / parts).ceil();
  final out = BytesBuilder();
  for (var i = 0; i < parts; i++) {
    final piece = profile.sublist(
      i * size,
      min(profile.length, (i + 1) * size),
    );
    out.add(
      segment(0xe2, [
        ...'ICC_PROFILE\u0000'.codeUnits,
        i + 1,
        total ?? parts,
        ...piece,
      ]),
    );
  }
  return out.takeBytes();
}

/// Replaces the first segment (the JFIF header Pillow writes) with [replacement].
Uint8List _replaceHeader(Uint8List jpeg, Uint8List replacement) {
  final first = 2 + 2 + ((jpeg[4] << 8) | jpeg[5]);
  return Uint8List.fromList([
    0xff,
    0xd8,
    ...replacement,
    ...jpeg.sublist(first),
  ]);
}

Uint8List _body(Uint8List jpeg) {
  // From the first table or frame marker to the end: the bytes the remover must not touch.
  var from = -1;
  var i = 2;
  while (i + 4 <= jpeg.length) {
    final marker = jpeg[i + 1];
    if (marker == 0xdb || marker == 0xc4 || marker == 0xc0 || marker == 0xc2) {
      from = i;
      break;
    }
    i += 2 + ((jpeg[i + 2] << 8) | jpeg[i + 3]);
  }
  return jpeg.sublist(from);
}

void main() {
  group('a JPEG with every kind of location and personal metadata', () {
    for (final entry in _bases.entries) {
      test('${entry.key}: only image data and fixed headers remain', () async {
        final input = leaky(entry.value, orientation: 1);
        expect(leaks(input), isNotEmpty, reason: 'the fixture must leak');

        final out = await _strip(input);

        out.stripped;
        expect(leaks(out.bytes), isEmpty);
        expect(out.bytes.length, lessThan(input.length));
      });

      testWidgets('${entry.key}: the decoded pixels are identical', (
        tester,
      ) async {
        final input = leaky(entry.value, orientation: 1);
        await tester.runAsync(() async {
          final out = (await _strip(input))..stripped;
          final before = await _decode(input);
          final after = await _decode(out.bytes);
          expect((after.width, after.height), (before.width, before.height));
          expect(after.rgba, before.rgba);
        });
      });
    }

    test(
      'the tables and scans are copied byte for byte, never re-encoded',
      () async {
        for (final base in [jpegProgressive, jpegBaseline420]) {
          final out = await _strip(leaky(base));
          out.stripped;
          expect(_body(out.bytes), _body(base));
        }
      },
    );

    test(
      'the embedded thumbnail, maker note and serial number are gone',
      () async {
        final input = leaky(jpegBaseline420);
        var soi = 0;
        for (var i = 0; i < input.length - 2; i++) {
          if (input[i] == 0xff &&
              input[i + 1] == 0xd8 &&
              input[i + 2] == 0xff) {
            soi++;
          }
        }
        expect(
          soi,
          greaterThan(1),
          reason: 'the fixture embeds a second picture',
        );

        final out = await _strip(input);

        out.stripped;
        expect(leaks(out.bytes), isEmpty);
      },
    );

    test('a metadata-free file comes out as a clean file of its own', () async {
      final out = await _strip(jpegBaseline420);

      out.stripped;
      expect(leaks(out.bytes), isEmpty);
    });
  });

  group('headers are rebuilt, never copied', () {
    test('a JFIF header with density, a thumbnail and trailing bytes becomes the fixed one', () async {
      final noisy = segment(0xe0, [
        ...'JFIF\u0000'.codeUnits,
        1,
        2,
        1,
        0x01,
        0x2c,
        0x01,
        0x2c,
        1,
        1,
        255,
        0,
        0,
        ...'LOCATION-IN-THUMB'.codeUnits,
      ]);
      final input = _replaceHeader(jpegBaseline420, noisy);

      final out = await _strip(input);

      out.stripped;
      expect(out.bytes.sublist(2, 2 + fixedJfif.length), fixedJfif);
      expect(String.fromCharCodes(out.bytes), isNot(contains('LOCATION')));
      expect(leaks(out.bytes), isEmpty);
    });

    test(
      'an Adobe header becomes the fixed one with only its transform',
      () async {
        final adobe = segment(0xee, [
          ...'Adobe'.codeUnits,
          0,
          101,
          0xde,
          0xad,
          0xbe,
          0xef,
          1,
        ]);
        final input = _replaceHeader(jpegBaseline420, adobe);

        final out = await _strip(input);

        out.stripped;
        expect(out.bytes.sublist(2, 2 + 16), fixedAdobe(1));
        expect(leaks(out.bytes), isEmpty);
      },
    );

    test(
      'an Adobe header with an unknown transform or spare bytes is refused',
      () async {
        for (final payload in [
          [...'Adobe'.codeUnits, 0, 100, 0, 0, 0, 0, 7],
          [...'Adobe'.codeUnits, 0, 100, 0, 0, 0, 0, 1, 9],
        ]) {
          final input = _replaceHeader(jpegBaseline420, segment(0xee, payload));
          expect(
            (await _strip(input)).refusal,
            PhotosJpegRefusal.ambiguousMetadata,
          );
        }
      },
    );

    test(
      'JFIF together with Adobe is refused: decoders would disagree',
      () async {
        final input = insertAfterFirstSegment(jpegBaseline420, [
          segment(0xee, [...'Adobe'.codeUnits, 0, 100, 0, 0, 0, 0, 0]),
        ]);

        expect(
          (await _strip(input)).refusal,
          PhotosJpegRefusal.ambiguousMetadata,
        );
      },
    );
  });

  group('orientation', () {
    for (var orientation = 1; orientation <= 8; orientation++) {
      testWidgets('$orientation is carried over and decodes the same', (
        tester,
      ) async {
        final input = leaky(jpegBaseline420, orientation: orientation);
        await tester.runAsync(() async {
          final out = await _strip(input);

          expect(out.stripped.orientation, orientation);
          expect(exifOrientationOf(out.bytes), orientation);
          expect(leaks(out.bytes), isEmpty);
          final before = await _decode(input);
          final after = await _decode(out.bytes);
          expect((after.width, after.height), (before.width, before.height));
          expect(after.rgba, before.rgba);
        });
      });
    }

    test(
      'the orientation block is the fixed one, nothing of the original EXIF',
      () async {
        final out = await _strip(leaky(jpegBaseline420, orientation: 6));

        final at = _find(out.bytes, [0xff, 0xe1]);
        expect(out.bytes.sublist(at, at + 36), fixedOrientation(6));
      },
    );

    test('without EXIF no orientation block is written', () async {
      final out = await _strip(jpegBaseline420);

      expect(exifOrientationOf(out.bytes), 1);
      expect(_find(out.bytes, [0xff, 0xe1]), -1);
    });

    test('an XMP orientation that disagrees with EXIF is refused', () async {
      final input = leaky(jpegBaseline420, orientation: 6, xmpOrientation: 3);

      expect(
        (await _strip(input)).refusal,
        PhotosJpegRefusal.ambiguousMetadata,
      );
    });

    test('an XMP orientation that agrees is accepted and not copied', () async {
      final out = await _strip(
        leaky(jpegBaseline420, orientation: 6, xmpOrientation: 6),
      );

      expect(out.stripped.orientation, 6);
      expect(leaks(out.bytes), isEmpty);
    });

    test('an orientation outside 1 to 8 is refused', () async {
      final input = insertAfterFirstSegment(jpegBaseline420, [
        exifSegment(orientation: 9),
      ]);

      expect(
        (await _strip(input)).refusal,
        PhotosJpegRefusal.ambiguousMetadata,
      );
    });

    test(
      'EXIF that arrives after the first scan is refused, not guessed',
      () async {
        final input = _afterFirstScanData(
          jpegProgressive,
          exifSegment(orientation: 6),
        );

        expect(
          (await _strip(input)).refusal,
          PhotosJpegRefusal.ambiguousMetadata,
        );
      },
    );
  });

  group('colour profiles', () {
    final withProfile = insertAfterFirstSegment(jpegBaseline420, [
      _iccSegments(syntheticIccProfile),
    ]);

    test(
      'an unknown profile is refused by default, however harmless it looks',
      () async {
        expect(
          (await _strip(withProfile)).refusal,
          PhotosJpegRefusal.unsupportedColorProfile,
        );
      },
    );

    test('an exact allowed profile is rewritten as one fresh chunk', () async {
      final split = insertAfterFirstSegment(jpegBaseline420, [
        _iccSegments(syntheticIccProfile, parts: 3),
      ]);

      final out = await _strip(split, profiles: {_profileDigest});

      out.stripped;
      expect(leaks(out.bytes, allowedProfile: syntheticIccProfile), isEmpty);
      var count = 0;
      for (var i = 0; i < out.bytes.length - 1; i++) {
        if (out.bytes[i] == 0xff && out.bytes[i + 1] == 0xe2) count++;
      }
      expect(count, 1);
    });

    test(
      'one changed byte, such as its description text, is refused',
      () async {
        for (final at in [20, 130, 300, syntheticIccProfile.length - 1]) {
          final edited = Uint8List.fromList(syntheticIccProfile)..[at] ^= 0x01;
          final input = insertAfterFirstSegment(jpegBaseline420, [
            _iccSegments(edited),
          ]);

          expect(
            (await _strip(input, profiles: {_profileDigest})).refusal,
            PhotosJpegRefusal.unsupportedColorProfile,
            reason: 'byte $at',
          );
        }
      },
    );

    test('a profile with text appended is refused', () async {
      final padded = Uint8List.fromList([
        ...syntheticIccProfile,
        ...'owner: someone'.codeUnits,
      ]);
      final input = insertAfterFirstSegment(jpegBaseline420, [
        _iccSegments(padded),
      ]);

      expect(
        (await _strip(input, profiles: {_profileDigest})).refusal,
        PhotosJpegRefusal.unsupportedColorProfile,
      );
    });

    test('a large profile is refused without being read in', () async {
      final big = Uint8List(40 * 1024);
      final input = insertAfterFirstSegment(jpegBaseline420, [
        _iccSegments(big),
      ]);

      expect(
        (await _strip(input, profiles: {_profileDigest})).refusal,
        PhotosJpegRefusal.unsupportedColorProfile,
      );
    });

    test('a missing, repeated or out-of-range chunk is refused', () async {
      final missing = insertAfterFirstSegment(jpegBaseline420, [
        _iccSegments(syntheticIccProfile, parts: 2, total: 3),
      ]);
      final repeated = insertAfterFirstSegment(jpegBaseline420, [
        _iccSegments(syntheticIccProfile, parts: 2),
        _iccSegments(syntheticIccProfile.sublist(0, 10)),
      ]);

      for (final input in [missing, repeated]) {
        expect(
          (await _strip(input, profiles: {_profileDigest})).refusal,
          PhotosJpegRefusal.ambiguousMetadata,
        );
      }
    });

    test('a profile after the first scan is refused', () async {
      final input = _afterFirstScanData(
        jpegProgressive,
        _iccSegments(syntheticIccProfile),
      );

      expect(
        (await _strip(input, profiles: {_profileDigest})).refusal,
        PhotosJpegRefusal.ambiguousMetadata,
      );
    });

    test(
      'a profile ID is dropped, and the rest of the profile is kept',
      () async {
        for (final id in [
          List.filled(16, 0xff),
          List.generate(16, (i) => i + 1),
          [...List.filled(15, 0), 1],
        ]) {
          final variant = Uint8List.fromList(syntheticIccProfile)
            ..setRange(84, 100, id);
          final input = insertAfterFirstSegment(jpegBaseline420, [
            _iccSegments(variant),
          ]);

          final out = await _strip(input, profiles: {_profileDigest});

          out.stripped;
          expect(
            leaks(out.bytes, allowedProfile: syntheticIccProfile),
            isEmpty,
            reason: 'the written profile is the canonical one, ID zeroed',
          );
          expect(_containsRun(out.bytes, variant), isFalse, reason: '$id');
        }
      },
    );

    test('any other single changed byte is refused, every position', () async {
      var checked = 0;
      for (var at = 0; at < syntheticIccProfile.length; at++) {
        if (at >= 84 && at < 100) continue;
        final edited = Uint8List.fromList(syntheticIccProfile)..[at] ^= 0x01;
        final input = insertAfterFirstSegment(jpegBaseline420, [
          _iccSegments(edited),
        ]);

        expect(
          (await _strip(input, profiles: {_profileDigest})).refusal,
          PhotosJpegRefusal.unsupportedColorProfile,
          reason: 'byte $at',
        );
        checked++;
      }
      expect(checked, syntheticIccProfile.length - 16);
    });

    test('a profile too short to hold an ID is refused', () async {
      for (final length in [0, 1, 99, 100]) {
        final input = insertAfterFirstSegment(jpegBaseline420, [
          _iccSegments(Uint8List(length)),
        ]);

        expect(
          (await _strip(input, profiles: {_profileDigest})).refusal,
          PhotosJpegRefusal.unsupportedColorProfile,
          reason: '$length bytes',
        );
      }
    });

    test('the default allowlist is exactly the six inspected profiles', () {
      expect(photosSafeColorProfiles, {
        // HP sRGB (two rendering intents), Apple Display P3, Adobe RGB (1998),
        // Google sRGB 2016 and 2023.
        '2b3aa1645779a9e634744faf9b01e9102b0c9b88fd6deced7934df86b949af7e',
        '3f6d674174f3804eb0dabdac90ae17486e898c5063a66f861c116ea033da8301',
        '0ff6958f98684c61f6bbdce1368ddeaf3873baf84545baba482e920d92a914c0',
        '304f569a83c1e5eddaddac54e99ed03339333db013738bb499ab64f049887e28',
        '4a3d5870ab9970ee4aeb7b3cdd7a3795a1dd3ceb89c5eed47d3bdde34ec85b54',
        '6196eb3d3d93aec893427dcd01d0678f4e6f9e4f7ee456d78cdd3b2997edef91',
      });
      expect(photosSafeColorProfiles, isNot(contains(_profileDigest)));
    });
  });

  group('refusals leave no file to share', () {
    test('bytes after the end of the image', () async {
      final trailer = Uint8List.fromList([
        ...leaky(jpegBaseline420),
        ...'MOTION-VIDEO-WITH-LOCATION'.codeUnits,
      ]);

      expect((await _strip(trailer)).refusal, PhotosJpegRefusal.trailingData);
    });

    test('a second picture appended after the first', () async {
      final two = Uint8List.fromList([...jpegBaseline420, ...jpegBaseline420]);

      expect((await _strip(two)).refusal, PhotosJpegRefusal.trailingData);
    });

    test('an MPF multi-picture index', () async {
      final input = insertAfterFirstSegment(jpegBaseline420, [mpfSegment()]);

      expect((await _strip(input)).refusal, PhotosJpegRefusal.multiImage);
    });

    test('a second start-of-image inside the header', () async {
      final input = insertAfterFirstSegment(jpegBaseline420, [
        Uint8List.fromList([0xff, 0xd8]),
      ]);

      expect((await _strip(input)).refusal, PhotosJpegRefusal.multiImage);
    });

    test('two EXIF blocks', () async {
      final input = insertAfterFirstSegment(jpegBaseline420, [
        exifSegment(),
        exifSegment(),
      ]);

      expect(
        (await _strip(input)).refusal,
        PhotosJpegRefusal.ambiguousMetadata,
      );
    });

    test('arithmetic, lossless and hierarchical frames', () async {
      for (final marker in [0xc3, 0xc9, 0xca, 0xdf, 0xde]) {
        final copy = Uint8List.fromList(jpegBaseline420);
        copy[_find(copy, [0xff, 0xc0]) + 1] = marker;

        expect(
          (await _strip(copy)).refusal,
          PhotosJpegRefusal.unsupportedFrame,
          reason: '$marker',
        );
      }
    });

    test('a 12-bit frame and a second frame header', () async {
      final at = _find(jpegBaseline420, [0xff, 0xc0]);
      final twelve = Uint8List.fromList(jpegBaseline420)..[at + 4] = 12;
      final size = (jpegBaseline420[at + 2] << 8) | jpegBaseline420[at + 3];
      final frame = jpegBaseline420.sublist(at, at + 2 + size);
      final doubled = Uint8List.fromList([
        ...jpegBaseline420.sublist(0, at),
        ...frame,
        ...jpegBaseline420.sublist(at),
      ]);

      expect(
        (await _strip(twelve)).refusal,
        PhotosJpegRefusal.unsupportedFrame,
      );
      expect(
        (await _strip(doubled)).refusal,
        PhotosJpegRefusal.unsupportedFrame,
      );
    });

    test('a marker that is none of the known kinds', () async {
      final input = insertAfterFirstSegment(jpegBaseline420, [
        segment(0xf0, [1, 2]),
      ]);

      expect(
        (await _strip(input)).refusal,
        PhotosJpegRefusal.unsupportedMarker,
      );
    });

    test(
      'data hidden in the spare bytes of a table, frame or scan header',
      () async {
        for (final marker in [0xdb, 0xc4, 0xc0, 0xda]) {
          final at = _find(jpegBaseline420, [0xff, marker]);
          final size = (jpegBaseline420[at + 2] << 8) | jpegBaseline420[at + 3];
          final padded = Uint8List.fromList([
            ...jpegBaseline420.sublist(0, at + 2 + size),
            0,
            1,
            2,
            3,
            ...jpegBaseline420.sublist(at + 2 + size),
          ]);
          padded[at + 2] = (size + 4) >> 8;
          padded[at + 3] = (size + 4) & 0xff;

          expect(
            (await _strip(padded)).refusal,
            PhotosJpegRefusal.malformed,
            reason: 'marker ${marker.toRadixString(16)}',
          );
        }
      },
    );

    test('a restart-interval segment of the wrong size', () async {
      final input = _beforeFirstScan(jpegBaseline420, segment(0xdd, [0, 4, 0]));

      expect((await _strip(input)).refusal, PhotosJpegRefusal.malformed);
    });

    test('not a JPEG, empty, and truncated at every length', () async {
      expect((await _strip(Uint8List(0))).refusal, PhotosJpegRefusal.malformed);
      expect(
        (await _strip(Uint8List.fromList('GIF89a'.codeUnits))).refusal,
        PhotosJpegRefusal.malformed,
      );
      final input = leaky(jpegBaseline420);
      for (var length = 0; length < input.length; length += 7) {
        final out = await _strip(input.sublist(0, length));
        expect(out.result, isA<PhotosJpegRefused>(), reason: 'length $length');
      }
    });

    test('a second pass that does not reproduce the file is refused', () async {
      final out = await _strip(
        jpegBaseline420,
        beforeVerify: (target) async {
          // A bug that let one more segment through would look like this.
          final bytes = target.readAsBytesSync();
          target.writeAsBytesSync([
            ...bytes.sublist(0, 2),
            ...commentSegment(),
            ...bytes.sublist(2),
          ]);
        },
      );

      expect(out.refusal, PhotosJpegRefusal.notVerified);
    });

    test('the caller can stop it before and during the work', () async {
      expect(
        (await _strip(jpegBaseline420, interrupted: () => true)).result,
        isA<PhotosJpegInterrupted>(),
      );
      var reads = 0;
      final out = await _strip(jpegBaseline420, interrupted: () => ++reads > 3);
      expect(out.result, isA<PhotosJpegInterrupted>());
    });
  });

  group('every input is either refused or clean', () {
    test(
      'random corruption never throws and never passes a planted value',
      () async {
        final random = Random(7);
        final input = leaky(jpegBaseline420, orientation: 6);
        var stripped = 0;
        var refused = 0;
        for (var i = 0; i < 400; i++) {
          final copy = Uint8List.fromList(input);
          for (var f = 0; f < 1 + random.nextInt(4); f++) {
            copy[random.nextInt(copy.length)] = random.nextInt(256);
          }
          final cut = random.nextInt(8) == 0
              ? copy.sublist(0, random.nextInt(copy.length))
              : copy;
          final out = await _strip(cut);
          switch (out.result) {
            case PhotosJpegStripped():
              stripped++;
              expect(leaks(out.bytes), isEmpty, reason: 'iteration $i');
            case PhotosJpegRefused():
              refused++;
            case PhotosJpegInterrupted():
              fail('nothing interrupted this run');
          }
        }
        expect(stripped, greaterThan(0));
        expect(refused, greaterThan(0));
      },
    );
  });

  group('large files', () {
    test('a 200 MiB photo is rewritten in bounded memory', () async {
      final folder = Directory.systemTemp.createTempSync('jpeg-big');
      addTearDown(() => folder.deleteSync(recursive: true));
      final source = File('${folder.path}/big.jpg');
      final target = File('${folder.path}/out.jpg');
      final base = leaky(jpegBaseline420);
      var sosEnd = 2;
      while (base[sosEnd + 1] != 0xda) {
        sosEnd += 2 + ((base[sosEnd + 2] << 8) | base[sosEnd + 3]);
      }
      sosEnd += 2 + ((base[sosEnd + 2] << 8) | base[sosEnd + 3]);
      final raf = source.openSync(mode: FileMode.write)
        ..writeFromSync(base.sublist(0, sosEnd));
      final block = Uint8List(1024 * 1024);
      for (var i = 0; i < block.length; i++) {
        block[i] = (i * 31) & 0x7f; // never 0xFF, so it reads as entropy data
      }
      const megabytes = 200;
      for (var i = 0; i < megabytes; i++) {
        raf.writeFromSync(block);
      }
      raf
        ..writeFromSync([0xff, 0xd9])
        ..closeSync();

      final before = ProcessInfo.currentRss;
      final result = await stripJpegFile(
        source: source,
        target: target,
        isInterrupted: () => false,
      );
      final grew = ProcessInfo.currentRss - before;

      expect(result, isA<PhotosJpegStripped>());
      expect(target.lengthSync(), greaterThan(megabytes * 1024 * 1024));
      expect(
        grew,
        lessThan(64 * 1024 * 1024),
        reason: 'not the whole file in memory',
      );
    }, timeout: const Timeout(Duration(minutes: 2)));
  });
}

bool _containsRun(Uint8List haystack, Uint8List needle) {
  for (var i = 0; i + needle.length <= haystack.length; i++) {
    var j = 0;
    while (j < needle.length && haystack[i + j] == needle[j]) {
      j++;
    }
    if (j == needle.length) return true;
  }
  return false;
}
