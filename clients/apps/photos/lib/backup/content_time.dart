import 'dart:convert';
import 'dart:io';
import 'dart:math';
import 'dart:typed_data';

// Where a photo's own data stands; what follows is the picture.
const _photoHead = 8 << 20;

final _exifTime = RegExp(r'((?:19|20)\d\d):(\d\d):(\d\d) (\d\d):(\d\d):(\d\d)');

/// When the content of [file] says it was made: a video's creation time, or the earliest EXIF
/// time of a photo, read as this phone's local time. Null when it says nothing.
///
/// Good enough to tell which of two items made at different times a file belongs to, and no
/// more: EXIF names no zone, and iCloud stamps the videos of a shared album when they are shared.
Future<DateTime?> contentTimeOf(File file) async {
  final input = await file.open();
  try {
    return await _movieTime(input) ?? await _photoTime(input);
  } finally {
    await input.close();
  }
}

// The boxes of an MPEG-4 or QuickTime file: `mvhd` in `moov` has the time.
Future<DateTime?> _movieTime(RandomAccessFile input) async {
  final length = await input.length();
  Future<({String type, int body, int end})?> box(int at, int limit) async {
    if (at + 8 > limit) return null;
    await input.setPosition(at);
    final head = ByteData.sublistView(await input.read(16));
    if (head.lengthInBytes < 8) return null;
    var size = head.getUint32(0);
    var body = at + 8;
    if (size == 1 && head.lengthInBytes == 16) {
      // A size this large cannot be a real one, and would be negative as a signed number.
      if (head.getUint32(8) > 0xffff) return null;
      size = head.getUint32(8) * 0x100000000 + head.getUint32(12);
      body = at + 16;
    } else if (size == 0) {
      size = limit - at;
    }
    if (at + size < body || at + size > limit) return null;
    final type = latin1.decode(Uint8List.sublistView(head, 4, 8));
    return (type: type, body: body, end: at + size);
  }

  Future<({String type, int body, int end})?> find(
    String type,
    int from,
    int to,
  ) async {
    for (var at = from; ;) {
      final found = await box(at, to);
      if (found == null || found.type == type) return found;
      at = found.end;
    }
  }

  final movie = await find('moov', 0, length);
  if (movie == null) return null;
  final header = await find('mvhd', movie.body, movie.end);
  if (header == null) return null;
  await input.setPosition(header.body);
  final data = ByteData.sublistView(await input.read(12));
  if (data.lengthInBytes < 12) return null;
  final seconds = data.getUint8(0) == 1
      ? data.getUint32(4) * 0x100000000 + data.getUint32(8)
      : data.getUint32(4);
  // 0 and the start of 1970 are how writers say that they do not know.
  const unixEpoch = 2082844800;
  if (seconds <= unixEpoch || seconds > unixEpoch + 0xffffffff) return null;
  return DateTime.fromMillisecondsSinceEpoch(
    (seconds - unixEpoch) * 1000,
    isUtc: true,
  );
}

Future<DateTime?> _photoTime(RandomAccessFile input) async {
  await input.setPosition(0);
  final head = await input.read(min(_photoHead, await input.length()));
  DateTime? earliest;
  for (final match in _exifTime.allMatches(latin1.decode(head))) {
    final [year, month, day, hour, minute, second] = [
      for (var i = 1; i <= 6; i++) int.parse(match.group(i)!),
    ];
    if (month < 1 || month > 12 || day < 1 || day > 31 || hour > 23) continue;
    final time = DateTime(year, month, day, hour, minute, second).toUtc();
    if (earliest == null || time.isBefore(earliest)) earliest = time;
  }
  return earliest;
}
