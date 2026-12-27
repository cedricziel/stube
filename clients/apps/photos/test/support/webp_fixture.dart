import 'dart:convert';
import 'dart:typed_data';

/// A WebP file of [chunks], each a four-letter name and its data.
Uint8List webp(List<(String, List<int>)> chunks) {
  List<int> size(int n) => [n, n >> 8, n >> 16, n >> 24];
  final body = [
    ...ascii.encode('WEBP'),
    for (final (name, data) in chunks) ...[
      ...ascii.encode(name),
      ...size(data.length),
      ...data,
      if (data.length.isOdd) 0,
    ],
  ];
  return Uint8List.fromList([
    ...ascii.encode('RIFF'),
    ...size(body.length),
    ...body,
  ]);
}
