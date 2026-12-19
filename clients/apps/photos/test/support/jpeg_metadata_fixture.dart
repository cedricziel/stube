// Synthetic JPEGs that carry every kind of location the stripper must not pass on, and an
// independent leak scanner that does not share code with the stripper.
import 'dart:convert';
import 'dart:typed_data';

import 'jpeg_fixtures.dart';

export 'jpeg_fixtures.dart';

/// Text planted in places an ASCII search can find.
const sentinelPlace = 'Berlin-Mitte-SENTINEL';
const sentinelCoordinates = '52.5200N 13.4050E';

/// Binary rationals of the planted GPS position, both byte orders. 4121/100 and 5977/100 are
/// the seconds of 52 deg 31 min and 13 deg 24 min.
final sentinelRationals = <List<int>>[
  [0x19, 0x10, 0, 0, 0x64, 0, 0, 0],
  [0, 0, 0x10, 0x19, 0, 0, 0, 0x64],
  [0x59, 0x17, 0, 0, 0x64, 0, 0, 0],
  [0, 0, 0x17, 0x59, 0, 0, 0, 0x64],
];

Uint8List segment(int marker, List<int> payload) {
  final length = payload.length + 2;
  return Uint8List.fromList([
    0xff,
    marker,
    length >> 8,
    length & 0xff,
    ...payload,
  ]);
}

/// Where a segment may be inserted: right after the first segment (the JFIF header).
Uint8List insertAfterFirstSegment(Uint8List jpeg, List<Uint8List> extra) {
  final first = 2 + 2 + ((jpeg[4] << 8) | jpeg[5]);
  return Uint8List.fromList([
    ...jpeg.sublist(0, first),
    for (final s in extra) ...s,
    ...jpeg.sublist(first),
  ]);
}

Uint8List xmpSegment({bool gps = true, bool place = true, int? orientation}) {
  final text =
      '<?xpacket begin="" id="W5M0MpCehiHzreSzNTczkc9d"?>'
      '<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF '
      'xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">'
      '<rdf:Description xmlns:exif="http://ns.adobe.com/exif/1.0/" '
      'xmlns:photoshop="http://ns.adobe.com/photoshop/1.0/" '
      'xmlns:tiff="http://ns.adobe.com/tiff/1.0/" '
      '${orientation == null ? '' : 'tiff:Orientation="$orientation" '}'
      '${gps ? 'exif:GPSLatitude="52,31.2N" exif:GPSLongitude="13,24.3E" ' : ''}'
      '${place ? 'photoshop:City="$sentinelPlace" ' : ''}'
      'xmlns:dc="http://purl.org/dc/elements/1.1/"/></rdf:RDF></x:xmpmeta>'
      '<?xpacket end="w"?>';
  return segment(0xe1, [
    ...'http://ns.adobe.com/xap/1.0/\u0000'.codeUnits,
    ...utf8.encode(text),
  ]);
}

Uint8List iptcSegment() {
  // Photoshop 3.0 resource 0x0404 with a City dataset.
  final city = utf8.encode(sentinelPlace);
  final dataset = [0x1c, 2, 90, 0, city.length, ...city];
  final padded = dataset.length.isOdd ? [...dataset, 0] : dataset;
  return segment(0xed, [
    ...'Photoshop 3.0\u0000'.codeUnits,
    ...'8BIM'.codeUnits,
    0x04,
    0x04,
    0,
    0,
    0,
    0,
    0,
    dataset.length,
    ...padded,
  ]);
}

Uint8List commentSegment() =>
    segment(0xfe, '$sentinelCoordinates $sentinelPlace'.codeUnits);

Uint8List mpfSegment() =>
    segment(0xe2, [0x4d, 0x50, 0x46, 0, ...List.filled(24, 0)]);

Uint8List c2paSegment() =>
    segment(0xeb, [0x4a, 0x50, 0, 0, ...'c2pa$sentinelPlace'.codeUnits]);

/// A little-endian TIFF/EXIF writer that lays IFDs out one after another.
class _Tiff {
  final out = BytesBuilder();
  int get length => out.length;

  List<int> _u16(int v) => [v & 0xff, v >> 8 & 0xff];
  List<int> _u32(int v) => [
    v & 0xff,
    v >> 8 & 0xff,
    v >> 16 & 0xff,
    v >> 24 & 0xff,
  ];
}

class _Entry {
  _Entry(this.tag, this.type, this.count, this.data);
  final int tag;
  final int type;
  final int count;
  final List<int> data;
  int? pointsToIfd;
}

/// A full EXIF block: IFD0 (make, model, orientation), the Exif IFD (capture time, a maker note
/// holding the sentinel), a GPS IFD and an IFD1 thumbnail that is itself a JPEG with GPS.
Uint8List exifSegment({
  int orientation = 1,
  bool gps = true,
  bool thumbnail = true,
  String make = 'SyntheticCam',
  String model = 'Model-1',
  String captureTime = '2024:03:05 12:34:56',
  bool serial = true,
}) {
  final t = _Tiff();
  final bytes = BytesBuilder();
  List<int> u16(int v) => t._u16(v);
  List<int> u32(int v) => t._u32(v);
  List<int> ascii(String s) => [...s.codeUnits, 0];
  List<int> rational(int n, int d) => [...u32(n), ...u32(d)];

  final ifds = <String, List<_Entry>>{};
  ifds['ifd0'] = [
    _Entry(0x010f, 2, make.length + 1, ascii(make)),
    _Entry(0x0110, 2, model.length + 1, ascii(model)),
    _Entry(0x0112, 3, 1, u16(orientation)),
    _Entry(0x8769, 4, 1, u32(0))..pointsToIfd = 1,
    if (gps) _Entry(0x8825, 4, 1, u32(0))..pointsToIfd = 2,
  ];
  ifds['exif'] = [
    _Entry(0x9003, 2, captureTime.length + 1, ascii(captureTime)),
    if (serial) _Entry(0xa431, 2, 13, ascii('SERIAL-123456')),
    _Entry(
      0x927c,
      7,
      '$sentinelCoordinates $sentinelPlace'.length + 1,
      ascii('$sentinelCoordinates $sentinelPlace'),
    ),
  ];
  if (gps) {
    ifds['gps'] = [
      _Entry(0x0001, 2, 2, ascii('N')),
      _Entry(0x0002, 5, 3, [
        ...rational(52, 1),
        ...rational(31, 1),
        ...rational(4121, 100),
      ]),
      _Entry(0x0003, 2, 2, ascii('E')),
      _Entry(0x0004, 5, 3, [
        ...rational(13, 1),
        ...rational(24, 1),
        ...rational(5977, 100),
      ]),
    ];
  }
  final thumb = thumbnail ? _thumbnailJpeg() : null;
  if (thumb != null) {
    ifds['ifd1'] = [
      _Entry(0x0201, 4, 1, u32(0)),
      _Entry(0x0202, 4, 1, u32(thumb.length)),
    ];
  }

  // Layout: header, then each IFD followed by its out-of-line data.
  final order = ['ifd0', 'exif', if (gps) 'gps', if (thumb != null) 'ifd1'];
  final offsets = <String, int>{};
  var cursor = 8;
  for (final name in order) {
    offsets[name] = cursor;
    var size = 2 + ifds[name]!.length * 12 + 4;
    for (final e in ifds[name]!) {
      if (e.data.length > 4 && e.pointsToIfd == null) {
        size += e.data.length + (e.data.length & 1);
      }
    }
    cursor += size;
  }
  final thumbAt = cursor;
  bytes.add([0x49, 0x49, 0x2a, 0, 8, 0, 0, 0]);
  for (var i = 0; i < order.length; i++) {
    final name = order[i];
    final entries = ifds[name]!;
    var dataAt = offsets[name]! + 2 + entries.length * 12 + 4;
    final data = BytesBuilder();
    final table = BytesBuilder()..add(u16(entries.length));
    for (final e in entries) {
      table
        ..add(u16(e.tag))
        ..add(u16(e.type))
        ..add(u32(e.count));
      if (e.pointsToIfd != null) {
        final target = e.pointsToIfd == 1 ? 'exif' : 'gps';
        table.add(u32(offsets[target]!));
      } else if (e.tag == 0x0201) {
        table.add(u32(thumbAt));
      } else if (e.data.length <= 4) {
        table.add([...e.data, ...List.filled(4 - e.data.length, 0)]);
      } else {
        table.add(u32(dataAt));
        data.add(e.data);
        dataAt += e.data.length;
        if (e.data.length.isOdd) {
          data.add([0]);
          dataAt += 1;
        }
      }
    }
    final next = name == 'ifd0' && thumb != null ? offsets['ifd1']! : 0;
    table.add(u32(next));
    bytes
      ..add(table.takeBytes())
      ..add(data.takeBytes());
  }
  if (thumb != null) bytes.add(thumb);
  return segment(0xe1, [0x45, 0x78, 0x69, 0x66, 0, 0, ...bytes.takeBytes()]);
}

/// A complete small JPEG with its own EXIF GPS block, standing in for an embedded preview.
Uint8List _thumbnailJpeg() {
  final inner = exifSegment(gps: true, thumbnail: false, serial: false);
  return insertAfterFirstSegment(jpegBaseline420, [inner]);
}

/// [base] with every kind of location metadata added after its header.
Uint8List leaky(
  Uint8List base, {
  int orientation = 1,
  bool exif = true,
  bool xmp = true,
  bool iptc = true,
  bool comment = true,
  bool c2pa = true,
  int? xmpOrientation,
}) => insertAfterFirstSegment(base, [
  if (exif) exifSegment(orientation: orientation),
  if (xmp) xmpSegment(orientation: xmpOrientation),
  if (iptc) iptcSegment(),
  if (comment) commentSegment(),
  if (c2pa) c2paSegment(),
]);

/// The fixed headers a rewritten photo carries; nothing of the input is copied into them.
final fixedJfif = Uint8List.fromList([
  0xff, 0xe0, 0, 16, 0x4a, 0x46, 0x49, 0x46, 0, 1, 1, 0, 0, 1, 0, 1, 0, 0, //
]);

Uint8List fixedAdobe(int transform) => Uint8List.fromList([
  0xff, 0xee, 0, 14, 0x41, 0x64, 0x6f, 0x62, 0x65, 0, 100, 0, 0, 0, 0, //
  transform,
]);

Uint8List fixedOrientation(int orientation) => Uint8List.fromList([
  0xff, 0xe1, 0, 34, 0x45, 0x78, 0x69, 0x66, 0, 0, //
  0x49, 0x49, 0x2a, 0, 8, 0, 0, 0, 1, 0, //
  0x12, 0x01, 3, 0, 1, 0, 0, 0, orientation, 0, 0, 0, 0, 0, 0, 0, //
]);

/// What an independent reader finds that must not be in a metadata-free copy.
///
/// It shares nothing with the remover: it walks the markers on its own, searches raw bytes for
/// the planted values, and holds every header to the exact fixed shape the remover writes.
List<String> leaks(Uint8List out, {Uint8List? allowedProfile}) {
  final found = <String>[];
  final text = String.fromCharCodes(out).toLowerCase();
  for (final needle in [
    'berlin',
    'sentinel',
    '52.52',
    '13.40',
    'gps',
    'xmpmeta',
    'ns.adobe.com',
    'photoshop',
    'iptc',
    'c2pa',
    'serial',
    'makernote',
    'syntheticcam',
    'model-1',
    '2024:03:05',
  ]) {
    if (text.contains(needle)) found.add('text "$needle"');
  }
  for (final pattern in sentinelRationals) {
    if (_indexOf(out, pattern, 0) >= 0) {
      found.add('rational ${pattern.join(',')}');
    }
  }

  var pos = 2;
  var sos = false;
  while (!sos && pos + 4 <= out.length) {
    if (out[pos] != 0xff) {
      found.add('not a marker at $pos');
      break;
    }
    final m = out[pos + 1];
    final len = (out[pos + 2] << 8) | out[pos + 3];
    final whole = out.sublist(pos, pos + 2 + len);
    if (m == 0xd8) found.add('SOI inside segments');
    if (m == 0xfe) found.add('comment segment');
    if (m >= 0xe0 && m <= 0xef) {
      final ok = switch (m) {
        0xe0 => _same(whole, fixedJfif),
        0xe1 => _isFixedOrientation(whole),
        0xe2 =>
          allowedProfile != null &&
              _same(
                whole,
                Uint8List.fromList([
                  0xff,
                  0xe2,
                  (allowedProfile.length + 16) >> 8,
                  (allowedProfile.length + 16) & 0xff,
                  ...'ICC_PROFILE\u0000'.codeUnits,
                  1,
                  1,
                  ...allowedProfile,
                ]),
              ),
        0xee => whole.length == 16 && _same(whole, fixedAdobe(whole[15])),
        _ => false,
      };
      if (!ok) found.add('unexpected or altered APP${m - 0xe0}');
    }
    if (m == 0xda) sos = true;
    pos += 2 + len;
  }
  if (_indexOf(out.sublist(0, pos), [0xff, 0xd8], 2) >= 0) {
    found.add('second SOI');
  }
  if (out[out.length - 2] != 0xff || out[out.length - 1] != 0xd9) {
    found.add('no EOI at the end');
  }
  return found;
}

bool _same(Uint8List a, Uint8List b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

bool _isFixedOrientation(Uint8List whole) =>
    whole.length == 36 && _same(whole, fixedOrientation(whole[28]));

int _indexOf(List<int> data, List<int> pattern, int from) {
  outer:
  for (var i = from; i <= data.length - pattern.length; i++) {
    for (var j = 0; j < pattern.length; j++) {
      if (data[i + j] != pattern[j]) continue outer;
    }
    return i;
  }
  return -1;
}

/// The orientation an independent read of [out]'s EXIF gives, or 1 without EXIF.
int exifOrientationOf(Uint8List out) {
  var pos = 2;
  while (pos + 4 <= out.length && out[pos] == 0xff && out[pos + 1] != 0xda) {
    final len = (out[pos + 2] << 8) | out[pos + 3];
    if (out[pos + 1] == 0xe1 &&
        String.fromCharCodes(out.sublist(pos + 4, pos + 8)) == 'Exif') {
      final payload = out.sublist(pos + 4, pos + 2 + len);
      final d = ByteData.sublistView(payload);
      final ifd = 6 + d.getUint32(10, Endian.little);
      final n = d.getUint16(ifd, Endian.little);
      for (var i = 0; i < n; i++) {
        final at = ifd + 2 + i * 12;
        if (d.getUint16(at, Endian.little) == 0x0112) {
          return d.getUint16(at + 8, Endian.little);
        }
      }
    }
    pos += 2 + len;
  }
  return 1;
}
