import 'dart:io';
import 'dart:typed_data';

/// A preview as the server makes it, from a synthetic source, with libvips 8.16.1:
/// `vips thumbnail in.jpg 'out.jpg[Q=85,strip,interlace]' 1920 --height 1920 --size down`.
/// [name] is `plain`, `rotated` (EXIF orientation 6), `grey` or `p3` (Display P3).
Uint8List serverPreview([String name = 'plain']) =>
    File('test/fixtures/server_preview_$name.jpg').readAsBytesSync();
