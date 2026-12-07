import 'dart:convert';
import 'dart:ui';

/// The average colour of a ThumbHash, until the thumbnail itself arrives.
///
/// A ThumbHash stores a low-frequency picture; its first three bytes hold the luminance and the
/// two colour-difference averages. Decoding only those gives a flat colour that stands in for the
/// picture, which is what a tile shows while its thumbnail loads. A hash that does not decode
/// returns null, and the tile keeps its token surface.
Color? averageOfThumbhash(String hash) {
  final List<int> data;
  try {
    data = base64Decode(hash);
  } on FormatException {
    return null;
  }
  if (data.length < 3) return null;
  final header = data[0] | (data[1] << 8) | (data[2] << 16);
  final l = (header & 63) / 63;
  final p = ((header >> 6) & 63) / 31.5 - 1;
  final q = ((header >> 12) & 63) / 31.5 - 1;
  // LPQ back to RGB: p is the red-to-blue difference, q the red-to-green one.
  double channel(double value) => value.clamp(0.0, 1.0);
  return Color.from(
    alpha: 1,
    red: channel(l + q / 2 + p / 3),
    green: channel(l - q / 2 + p / 3),
    blue: channel(l - 2 * p / 3),
  );
}
