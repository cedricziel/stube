import 'dart:convert';

import 'package:flutter/widgets.dart' show StringCharacters;

/// The most bytes of an album title a ZIP name keeps, well inside the 255 bytes a file system
/// takes with the time after it.
const _titleBytes = 150;

/// Controls, the marks that reorder text on screen, and halves of a surrogate pair.
final _unprintable = RegExp(
  r'[\u0000-\u001f\u007f-\u009f\u200e\u200f\u202a-\u202e\u2066-\u2069\ud800-\udfff]',
  unicode: true,
);

/// Separators, and what Windows refuses in a name.
final _refused = RegExp(r'[\\/<>:"|?*]');

/// Device names Windows keeps for itself, whatever follows the first dot.
final _reserved = RegExp(
  r'^(con|prn|aux|nul|(com|lpt)[0-9\u00b9\u00b2\u00b3]) *(\.|$)',
  caseSensitive: false,
);

/// The file name of one ZIP export: the album's [title], or "Photos" for a selection (no title)
/// and for a title no file system could take, then [at], the phone's local time, so that one
/// export never replaces an earlier one.
String archiveFileName(String? title, DateTime at) {
  final clean = (title ?? '')
      .replaceAll(_unprintable, '')
      .replaceAll(_refused, ' ')
      .replaceAll(RegExp(r'\s+'), ' ')
      // No leading dot, which would hide the file.
      .replaceFirst(RegExp(r'^[ .]+'), '');
  final kept = StringBuffer();
  var bytes = 0;
  for (final character in clean.characters) {
    bytes += utf8.encode(character).length;
    if (bytes > _titleBytes) break;
    kept.write(character);
  }
  var name = kept.toString().trim();
  if (name.isEmpty || _reserved.hasMatch(name)) name = 'Photos';
  String two(int value) => value.toString().padLeft(2, '0');
  return '$name ${at.year}-${two(at.month)}-${two(at.day)} '
      '${two(at.hour)}.${two(at.minute)}.${two(at.second)}.zip';
}
