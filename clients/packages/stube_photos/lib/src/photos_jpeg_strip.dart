import 'dart:async';
import 'dart:io';
import 'dart:typed_data';

import 'package:crypto/crypto.dart';
import 'package:flutter/foundation.dart' show visibleForTesting;

/// Why a JPEG was not rewritten. A refusal produces nothing: the caller never falls back to
/// the original.
enum PhotosJpegRefusal {
  /// Not a JPEG, truncated, or a segment that does not hold exactly what its kind says.
  malformed,

  /// A frame type this remover does not handle: lossless, arithmetic, hierarchical, 12-bit or
  /// more than one frame.
  unsupportedFrame,

  /// A second picture: an MPF index or a second start-of-image.
  multiImage,

  /// Bytes after the end of the image: a motion-photo video, a gain map, an appended payload.
  trailingData,

  /// A marker outside every known kind, or a header too large to hold.
  unsupportedMarker,

  /// Metadata that cannot be told apart safely: two EXIF blocks, an unreadable one, an
  /// orientation XMP contradicts, JFIF with Adobe, or colour or orientation data after the
  /// first scan.
  ambiguousMetadata,

  /// An embedded colour profile that is not one of the exact standard profiles in
  /// [photosSafeColorProfiles], apart from its ID field.
  unsupportedColorProfile,

  /// The rewritten file did not survive a second pass over itself unchanged.
  notVerified,
}

/// How [stripJpegFile] ended.
sealed class PhotosJpegStripResult {
  const PhotosJpegStripResult();
}

/// [PhotosJpegStripResult.target] holds the rewritten photo, and it was verified.
final class PhotosJpegStripped extends PhotosJpegStripResult {
  /// Creates the result.
  const PhotosJpegStripped(this.orientation);

  /// The EXIF orientation carried over, 1 to 8. 1 means no orientation block was written.
  final int orientation;
}

/// The photo was not rewritten, for [reason].
final class PhotosJpegRefused extends PhotosJpegStripResult {
  /// Creates the refusal.
  const PhotosJpegRefused(this.reason);

  /// Why.
  final PhotosJpegRefusal reason;
}

/// The caller's `isInterrupted` answered true. Nothing usable was written.
final class PhotosJpegInterrupted extends PhotosJpegStripResult {
  /// Creates the result.
  const PhotosJpegInterrupted();
}

/// SHA-256 of the canonical bytes (see [_canonicalProfile]) of the colour profiles a rewritten
/// photo may carry. Each one is a standard vendor profile that was read tag by tag and holds
/// only colorimetry and its public name and copyright text, nothing about a device or a person:
///
///  * the HP "sRGB IEC61966-2.1" profile (3144 bytes), in its two published variants, which
///    differ only in the header's rendering intent (perceptual, relative colorimetric);
///  * Apple's "Display P3" (536 bytes);
///  * Adobe's "Adobe RGB (1998)" (560 bytes);
///  * Google's "sRGB IEC61966-2.1" (596 bytes), as shipped in 2016 and in 2023.
///
/// A profile is a table of arbitrary tags with free text, so nothing else passes, not even one
/// with the same name.
const photosSafeColorProfiles = {
  // HP sRGB, rendering intent 0.
  '2b3aa1645779a9e634744faf9b01e9102b0c9b88fd6deced7934df86b949af7e',
  // HP sRGB, rendering intent 1.
  '3f6d674174f3804eb0dabdac90ae17486e898c5063a66f861c116ea033da8301',
  // Apple Display P3.
  '0ff6958f98684c61f6bbdce1368ddeaf3873baf84545baba482e920d92a914c0',
  // Adobe RGB (1998).
  '304f569a83c1e5eddaddac54e99ed03339333db013738bb499ab64f049887e28',
  // Google sRGB, 2016.
  '4a3d5870ab9970ee4aeb7b3cdd7a3795a1dd3ceb89c5eed47d3bdde34ec85b54',
  // Google sRGB, 2023.
  '6196eb3d3d93aec893427dcd01d0678f4e6f9e4f7ee456d78cdd3b2997edef91',
};

/// The profile with its 16-byte ID (header bytes 84 to 99) set to zero, which the ICC format
/// defines as "not calculated". The ID is a fingerprint a vendor or a tool may fill in per
/// profile or even per file, and it plays no part in colour, so it is neither compared nor
/// written. Every other byte must match an allowed profile exactly.
Uint8List _canonicalProfile(Uint8List profile) {
  if (profile.length < 100) return profile;
  return Uint8List.fromList(profile)..fillRange(84, 100, 0);
}

const _maxProfileBytes = 4096;
const _maxHeaderBytes = 256 * 1024;
const _chunk = 64 * 1024;

/// Rewrites the JPEG at [source] into [target], keeping only what is needed to show the same
/// picture, and verifies the result.
///
/// The output is built, not edited. The image data (tables, frame header, scans) is copied
/// byte for byte, never re-encoded or resized. Around it the remover writes its own fixed
/// headers: a JFIF or Adobe header, an EXIF block holding only the orientation, and, when the
/// photo had one, the exact standard colour profile. Every segment it copies must be exactly
/// what its kind describes, with no spare bytes. Everything else (EXIF, XMP, IPTC, comments,
/// thumbnails, maker notes, any other segment) is not copied, so a segment this code has never
/// heard of cannot leak. Anything it cannot classify with certainty is refused.
///
/// Memory stays bounded: the file is read in [_chunk]-sized pieces and only the small header
/// is held. [isInterrupted] is read before every segment and every chunk. The written file is
/// then read back and run through the remover again, and must come out byte for byte the
/// same, or the result is [PhotosJpegRefusal.notVerified].
Future<PhotosJpegStripResult> stripJpegFile({
  required File source,
  required File target,
  required bool Function() isInterrupted,
  Set<String> safeColorProfiles = photosSafeColorProfiles,
  @visibleForTesting Future<void> Function(File target)? beforeVerify,
}) async {
  final out = await target.open(mode: FileMode.writeOnly);
  PhotosJpegStripResult first;
  try {
    first = await _run(
      source,
      _FileSink(out),
      isInterrupted,
      safeColorProfiles,
    );
    if (first is! PhotosJpegStripped) return first;
    await out.flush();
  } finally {
    await out.close();
  }
  await beforeVerify?.call(target);
  final check = _CompareSink(await target.open());
  try {
    final second = await _run(target, check, isInterrupted, safeColorProfiles);
    if (second is PhotosJpegInterrupted) return second;
    if (second is! PhotosJpegStripped ||
        second.orientation != first.orientation ||
        !await check.matchedAll()) {
      return const PhotosJpegRefused(PhotosJpegRefusal.notVerified);
    }
    return first;
  } on _Mismatch {
    return const PhotosJpegRefused(PhotosJpegRefusal.notVerified);
  } finally {
    await check.close();
  }
}

abstract interface class _Sink {
  Future<void> add(Uint8List bytes);
}

final class _FileSink implements _Sink {
  _FileSink(this._file);
  final RandomAccessFile _file;

  @override
  Future<void> add(Uint8List bytes) => _file.writeFrom(bytes);
}

final class _Mismatch implements Exception {
  const _Mismatch();
}

final class _CompareSink implements _Sink {
  _CompareSink(this._file);
  final RandomAccessFile _file;
  var _at = 0;

  @override
  Future<void> add(Uint8List bytes) async {
    final expected = await _file.read(bytes.length);
    if (expected.length != bytes.length) throw const _Mismatch();
    for (var i = 0; i < bytes.length; i++) {
      if (expected[i] != bytes[i]) throw const _Mismatch();
    }
    _at += bytes.length;
  }

  Future<bool> matchedAll() async => _at == await _file.length();

  Future<void> close() => _file.close();
}

final class _Refuse implements Exception {
  const _Refuse(this.reason);
  final PhotosJpegRefusal reason;
}

final class _Interrupted implements Exception {
  const _Interrupted();
}

Future<PhotosJpegStripResult> _run(
  File source,
  _Sink sink,
  bool Function() isInterrupted,
  Set<String> safeProfiles,
) async {
  final file = await source.open();
  try {
    return await _Stripper(file, sink, isInterrupted, safeProfiles).run();
  } on _Refuse catch (refusal) {
    return PhotosJpegRefused(refusal.reason);
  } on _Interrupted {
    return const PhotosJpegInterrupted();
  } finally {
    await file.close();
  }
}

const _exifId = [0x45, 0x78, 0x69, 0x66, 0, 0];
const _xmpId = 'http://ns.adobe.com/xap/1.0/\u0000';
const _iccId = 'ICC_PROFILE\u0000';
const _mpfId = [0x4d, 0x50, 0x46, 0];
const _jfifId = [0x4a, 0x46, 0x49, 0x46, 0];
const _adobeId = [0x41, 0x64, 0x6f, 0x62, 0x65];

class _Stripper {
  _Stripper(this.file, this.sink, this.isInterrupted, this.safeProfiles);

  final RandomAccessFile file;
  final _Sink sink;
  final bool Function() isInterrupted;
  final Set<String> safeProfiles;

  late final int length;
  final head = BytesBuilder(copy: false);
  final iccChunks = <int, Uint8List>{};
  var iccTotal = 0;
  var iccBytes = 0;
  var sawJfif = false;
  int? adobeTransform;
  var sawExif = false;
  var orientation = 1;
  int? xmpOrientation;
  var sawFrame = false;
  var scans = 0;

  Never _no(PhotosJpegRefusal reason) => throw _Refuse(reason);

  void _check() {
    if (isInterrupted()) throw const _Interrupted();
  }

  Future<Uint8List> _read(int at, int count) async {
    if (at + count > length) _no(PhotosJpegRefusal.malformed);
    await file.setPosition(at);
    final bytes = await file.read(count);
    if (bytes.length != count) _no(PhotosJpegRefusal.malformed);
    return bytes;
  }

  Future<PhotosJpegStripResult> run() async {
    length = await file.length();
    final soi = await _read(0, length < 4 ? 0 : 2);
    if (length < 4 || soi[0] != 0xff || soi[1] != 0xd8) {
      _no(PhotosJpegRefusal.malformed);
    }
    var pos = 2;
    var started =
        false; // the output header has been written (first SOS reached)
    while (true) {
      _check();
      final marker = await _markerAt(pos);
      if (marker == 0xd9) {
        if (scans == 0) _no(PhotosJpegRefusal.malformed);
        if (pos + 2 != length) _no(PhotosJpegRefusal.trailingData);
        await sink.add(Uint8List.fromList([0xff, 0xd9]));
        return PhotosJpegStripped(orientation);
      }
      final seg = await _header(pos, marker);
      if (marker == 0xda) {
        if (!sawFrame) _no(PhotosJpegRefusal.malformed);
        if (!started) {
          await _writeHeader();
          started = true;
        }
        final payload = await _read(seg.start, seg.end - seg.start);
        _validateSos(payload);
        await sink.add(_whole(marker, payload));
        scans++;
        pos = await _copyScan(seg.end);
        continue;
      }
      pos = await _segment(pos, marker, seg, started);
    }
  }

  Future<int> _markerAt(int pos) async {
    final two = await _read(pos, 2);
    if (two[0] != 0xff) _no(PhotosJpegRefusal.malformed);
    return two[1];
  }

  Future<({int start, int end})> _header(int pos, int marker) async {
    if (marker == 0xd8) _no(PhotosJpegRefusal.multiImage);
    if (marker == 0xff ||
        marker == 0x00 ||
        marker == 0x01 ||
        (marker >= 0xd0 && marker <= 0xd7)) {
      _no(PhotosJpegRefusal.malformed);
    }
    final len = await _read(pos + 2, 2);
    final size = (len[0] << 8) | len[1];
    if (size < 2 || pos + 2 + size > length) _no(PhotosJpegRefusal.malformed);
    return (start: pos + 4, end: pos + 2 + size);
  }

  Uint8List _whole(int marker, Uint8List payload) {
    final size = payload.length + 2;
    return Uint8List.fromList([
      0xff,
      marker,
      size >> 8,
      size & 0xff,
      ...payload,
    ]);
  }

  /// Handles one segment before or between scans and returns where the next one starts.
  Future<int> _segment(
    int pos,
    int marker,
    ({int start, int end}) seg,
    bool started,
  ) async {
    final size = seg.end - seg.start;
    switch (marker) {
      case 0xc0 || 0xc1 || 0xc2:
        if (sawFrame) _no(PhotosJpegRefusal.unsupportedFrame);
        final payload = await _read(seg.start, size);
        _validateFrame(payload);
        sawFrame = true;
        await _keep(marker, payload, started);
      case 0xc3 ||
          0xc5 ||
          0xc6 ||
          0xc7 ||
          0xc8 ||
          0xc9 ||
          0xca ||
          0xcb ||
          0xcd ||
          0xce ||
          0xcf ||
          0xdc ||
          0xde ||
          0xdf:
        _no(PhotosJpegRefusal.unsupportedFrame);
      case 0xc4 || 0xdb || 0xdd:
        final payload = await _read(seg.start, size);
        switch (marker) {
          case 0xc4:
            _validateHuffman(payload);
          case 0xdb:
            _validateQuantization(payload);
          default:
            if (payload.length != 2) _no(PhotosJpegRefusal.malformed);
        }
        await _keep(marker, payload, started);
      case 0xe0:
        final id = await _read(seg.start, size < 5 ? size : 5);
        if (_starts(id, _jfifId)) {
          if (started) _no(PhotosJpegRefusal.ambiguousMetadata);
          final payload = await _read(seg.start, size);
          if (size < 14 || payload[5] != 1) _no(PhotosJpegRefusal.malformed);
          sawJfif = true;
        }
      case 0xe1:
        await _app1(seg, size, started);
      case 0xe2:
        await _app2(seg, size, started);
      case 0xee:
        final id = await _read(seg.start, size < 5 ? size : 5);
        if (_starts(id, _adobeId)) {
          if (started || size != 12 || adobeTransform != null) {
            _no(PhotosJpegRefusal.ambiguousMetadata);
          }
          final payload = await _read(seg.start, size);
          if (payload[11] > 2) _no(PhotosJpegRefusal.ambiguousMetadata);
          adobeTransform = payload[11];
        }
      case >= 0xe3 && <= 0xed || 0xef || 0xfe:
        break; // dropped unread
      default:
        _no(PhotosJpegRefusal.unsupportedMarker);
    }
    return seg.end;
  }

  /// Table and frame segments are held until the first scan and written straight after it.
  Future<void> _keep(int marker, Uint8List payload, bool started) async {
    final bytes = _whole(marker, payload);
    if (started) {
      await sink.add(bytes);
      return;
    }
    head.add(bytes);
    if (head.length > _maxHeaderBytes) _no(PhotosJpegRefusal.unsupportedMarker);
  }

  Future<void> _app1(({int start, int end}) seg, int size, bool started) async {
    final id = await _read(seg.start, size < 29 ? size : 29);
    if (_starts(id, _exifId)) {
      if (sawExif || started) _no(PhotosJpegRefusal.ambiguousMetadata);
      sawExif = true;
      orientation = _exifOrientation(await _read(seg.start, size));
    } else if (_startsText(id, _xmpId)) {
      final text = String.fromCharCodes(await _read(seg.start, size));
      final found = RegExp(r'tiff:Orientation\s*(?:=\s*"|>\s*)(\d+)')
          .allMatches(text)
          .map((m) => int.parse(m.group(1)!))
          .toSet();
      if (found.length > 1) _no(PhotosJpegRefusal.ambiguousMetadata);
      if (found.isNotEmpty) xmpOrientation = found.single;
    }
  }

  Future<void> _app2(({int start, int end}) seg, int size, bool started) async {
    final id = await _read(seg.start, size < 14 ? size : 14);
    if (_starts(id, _mpfId)) _no(PhotosJpegRefusal.multiImage);
    if (!_startsText(id, _iccId)) return;
    if (started || size < 14) _no(PhotosJpegRefusal.ambiguousMetadata);
    final sequence = id[12];
    final total = id[13];
    iccBytes += size - 14;
    if (sequence == 0 ||
        total == 0 ||
        sequence > total ||
        iccChunks.containsKey(sequence) ||
        (iccTotal != 0 && iccTotal != total)) {
      _no(PhotosJpegRefusal.ambiguousMetadata);
    }
    // A profile that is too large is refused before it is read: only an exact standard
    // profile can pass, and every one of them is small.
    if (iccBytes > _maxProfileBytes) {
      _no(PhotosJpegRefusal.unsupportedColorProfile);
    }
    iccTotal = total;
    iccChunks[sequence] = (await _read(seg.start, size)).sublist(14);
  }

  Future<void> _writeHeader() async {
    if (sawJfif && adobeTransform != null) {
      _no(PhotosJpegRefusal.ambiguousMetadata);
    }
    final xmp = xmpOrientation;
    if (xmp != null && xmp != orientation) {
      _no(PhotosJpegRefusal.ambiguousMetadata);
    }
    Uint8List? profile;
    if (iccTotal != 0) {
      if (iccChunks.length != iccTotal) {
        _no(PhotosJpegRefusal.ambiguousMetadata);
      }
      final builder = BytesBuilder(copy: false);
      for (var i = 1; i <= iccTotal; i++) {
        builder.add(iccChunks[i]!);
      }
      profile = _canonicalProfile(builder.takeBytes());
      if (!safeProfiles.contains(sha256.convert(profile).toString())) {
        _no(PhotosJpegRefusal.unsupportedColorProfile);
      }
    }
    await sink.add(Uint8List.fromList([0xff, 0xd8]));
    if (sawJfif) {
      // Fixed: version 1.01, no density unit, 1:1, no thumbnail.
      await sink.add(
        Uint8List.fromList([
          0xff,
          0xe0,
          0,
          16,
          0x4a,
          0x46,
          0x49,
          0x46,
          0,
          1,
          1,
          0,
          0,
          1,
          0,
          1,
          0,
          0, //
        ]),
      );
    }
    final transform = adobeTransform;
    if (transform != null) {
      await sink.add(
        Uint8List.fromList([
          0xff,
          0xee,
          0,
          14,
          ...'Adobe'.codeUnits,
          0,
          100,
          0,
          0,
          0,
          0,
          transform, //
        ]),
      );
    }
    if (orientation != 1) await sink.add(_orientationBlock(orientation));
    if (profile != null) {
      final size = profile.length + 16;
      await sink.add(
        Uint8List.fromList([
          0xff, 0xe2, size >> 8, size & 0xff, //
          ..._iccId.codeUnits, 1, 1, ...profile,
        ]),
      );
    }
    await sink.add(head.takeBytes());
  }

  /// Copies entropy-coded data up to the next real marker and returns where it is.
  Future<int> _copyScan(int from) async {
    var pos = from;
    while (true) {
      _check();
      if (pos >= length) _no(PhotosJpegRefusal.malformed);
      await file.setPosition(pos);
      final block = await file.read(_chunk);
      if (block.isEmpty) _no(PhotosJpegRefusal.malformed);
      final atEnd = pos + block.length >= length;
      var i = 0;
      var stop = -1;
      while (i < block.length) {
        if (block[i] != 0xff) {
          i++;
          continue;
        }
        if (i + 1 >= block.length) {
          // The marker byte is in the next block, unless the file ends here.
          if (atEnd) _no(PhotosJpegRefusal.malformed);
          break;
        }
        final next = block[i + 1];
        if (next == 0x00 || (next >= 0xd0 && next <= 0xd7)) {
          i += 2;
          continue;
        }
        if (next == 0xff) _no(PhotosJpegRefusal.malformed);
        stop = i;
        break;
      }
      final end = stop >= 0 ? stop : i;
      if (end > 0) await sink.add(Uint8List.sublistView(block, 0, end));
      pos += end;
      if (stop >= 0) return pos;
    }
  }

  // ---- Segment checks: each must be exactly what its kind says, with no spare bytes.

  void _validateFrame(Uint8List p) {
    if (p.length < 6 || p[0] != 8) _no(PhotosJpegRefusal.unsupportedFrame);
    final components = p[5];
    final height = (p[1] << 8) | p[2];
    final width = (p[3] << 8) | p[4];
    if (components < 1 ||
        components > 4 ||
        height == 0 ||
        width == 0 ||
        p.length != 6 + 3 * components) {
      _no(PhotosJpegRefusal.malformed);
    }
    for (var c = 0; c < components; c++) {
      final sampling = p[7 + 3 * c];
      final table = p[8 + 3 * c];
      if ((sampling >> 4) < 1 ||
          (sampling >> 4) > 4 ||
          (sampling & 15) < 1 ||
          (sampling & 15) > 4 ||
          table > 3) {
        _no(PhotosJpegRefusal.malformed);
      }
    }
  }

  void _validateQuantization(Uint8List p) {
    var at = 0;
    if (p.isEmpty) _no(PhotosJpegRefusal.malformed);
    while (at < p.length) {
      final precision = p[at] >> 4;
      if (precision > 1 || (p[at] & 15) > 3) _no(PhotosJpegRefusal.malformed);
      at += 1 + 64 * (precision + 1);
    }
    if (at != p.length) _no(PhotosJpegRefusal.malformed);
  }

  void _validateHuffman(Uint8List p) {
    var at = 0;
    if (p.isEmpty) _no(PhotosJpegRefusal.malformed);
    while (at < p.length) {
      if (at + 17 > p.length || (p[at] >> 4) > 1 || (p[at] & 15) > 3) {
        _no(PhotosJpegRefusal.malformed);
      }
      var symbols = 0;
      for (var i = 1; i <= 16; i++) {
        symbols += p[at + i];
      }
      if (symbols > 256) _no(PhotosJpegRefusal.malformed);
      at += 17 + symbols;
    }
    if (at != p.length) _no(PhotosJpegRefusal.malformed);
  }

  void _validateSos(Uint8List p) {
    if (p.isEmpty) _no(PhotosJpegRefusal.malformed);
    final components = p[0];
    if (components < 1 || components > 4 || p.length != 4 + 2 * components) {
      _no(PhotosJpegRefusal.malformed);
    }
  }

  /// The orientation of an EXIF block, 1 when it has none. Anything unreadable is refused.
  int _exifOrientation(Uint8List p) {
    const tiff = 6;
    if (p.length < tiff + 8) _no(PhotosJpegRefusal.ambiguousMetadata);
    final big = p[tiff] == 0x4d && p[tiff + 1] == 0x4d;
    final little = p[tiff] == 0x49 && p[tiff + 1] == 0x49;
    if (!big && !little) _no(PhotosJpegRefusal.ambiguousMetadata);
    final data = ByteData.sublistView(p);
    final endian = big ? Endian.big : Endian.little;
    if (data.getUint16(tiff + 2, endian) != 42) {
      _no(PhotosJpegRefusal.ambiguousMetadata);
    }
    final ifd = tiff + data.getUint32(tiff + 4, endian);
    if (ifd < tiff + 8 || ifd + 2 > p.length) {
      _no(PhotosJpegRefusal.ambiguousMetadata);
    }
    final count = data.getUint16(ifd, endian);
    if (ifd + 2 + count * 12 > p.length) {
      _no(PhotosJpegRefusal.ambiguousMetadata);
    }
    int? found;
    for (var i = 0; i < count; i++) {
      final at = ifd + 2 + i * 12;
      if (data.getUint16(at, endian) != 0x0112) continue;
      if (found != null) _no(PhotosJpegRefusal.ambiguousMetadata);
      final type = data.getUint16(at + 2, endian);
      final n = data.getUint32(at + 4, endian);
      final value = data.getUint16(at + 8, endian);
      if (type != 3 || n != 1 || value < 1 || value > 8) {
        _no(PhotosJpegRefusal.ambiguousMetadata);
      }
      found = value;
    }
    return found ?? 1;
  }
}

/// A new APP1 block, little-endian, with one IFD entry: [orientation].
Uint8List _orientationBlock(int orientation) => Uint8List.fromList([
  0xff, 0xe1, 0, 34, //
  ..._exifId,
  0x49, 0x49, 0x2a, 0, 8, 0, 0, 0, // header, IFD0 at 8
  1, 0, // one entry
  0x12, 0x01, 3, 0, 1, 0, 0, 0, orientation, 0, 0, 0,
  0, 0, 0, 0, // no next IFD
]);

bool _starts(List<int> bytes, List<int> prefix) {
  if (bytes.length < prefix.length) return false;
  for (var i = 0; i < prefix.length; i++) {
    if (bytes[i] != prefix[i]) return false;
  }
  return true;
}

bool _startsText(List<int> bytes, String prefix) =>
    _starts(bytes, prefix.codeUnits);
