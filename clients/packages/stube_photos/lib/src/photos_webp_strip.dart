import 'dart:typed_data';

/// [bytes] without their EXIF and XMP chunks, or null when they are not a whole WebP file.
/// Whatever follows the file is dropped. It does what the server does before it stores a
/// preview, for previews stored before it did.
Uint8List? webpWithoutMetadata(Uint8List bytes) {
  bool named(int at, String name) =>
      String.fromCharCodes(bytes, at, at + 4) == name;
  if (bytes.length < 12 || !named(0, 'RIFF') || !named(8, 'WEBP')) return null;
  final data = ByteData.sublistView(bytes);
  final end = 8 + data.getUint32(4, Endian.little);
  if (end < 12 || end > bytes.length) return null;
  final kept = BytesBuilder()..add(bytes.sublist(8, 12));
  var at = 12;
  while (at < end) {
    if (end - at < 8) return null;
    final size = data.getUint32(at + 4, Endian.little);
    // A chunk of odd length is followed by a padding byte.
    final next = at + 8 + size + size % 2;
    if (next > end) return null;
    if (!named(at, 'EXIF') && !named(at, 'XMP ')) {
      final chunk = bytes.sublist(at, next);
      // The flags that announce the two chunks dropped here.
      if (named(at, 'VP8X')) {
        if (size == 0) return null;
        chunk[8] &= ~0x0c;
      }
      kept.add(chunk);
    }
    at = next;
  }
  final body = kept.takeBytes();
  final length = ByteData(4)..setUint32(0, body.length, Endian.little);
  return (BytesBuilder()
        ..add(bytes.sublist(0, 4))
        ..add(length.buffer.asUint8List())
        ..add(body))
      .takeBytes();
}
