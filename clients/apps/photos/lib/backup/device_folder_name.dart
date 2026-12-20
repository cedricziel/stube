import 'dart:convert' show utf8;

import 'package:unorm_dart/unorm_dart.dart' as unorm;

/// What is wrong with a device folder name, in the order the rules are asked.
enum DeviceFolderNameFault {
  /// The name is empty.
  empty,

  /// The name starts or ends with whitespace.
  edgeWhitespace,

  /// The name is longer than 255 bytes of UTF-8 once in NFC.
  tooLong,

  /// The name is `.` or `..`.
  dot,

  /// The name holds `/` or `\`.
  separator,

  /// The name holds NUL or another control character.
  control,
}

/// The first rule [name] breaks as a folder name `Photos/<name>`, or null: the rules of the setup
/// form and of the Files API (`Name::parse`). [name] is taken as it is, so an empty or an
/// untrimmed one is refused; the form trims what is typed before it asks. It is NFC, 1 to 255
/// bytes of UTF-8, not `.` or `..`, and holds no `/`, `\`, NUL or control character.
///
/// Registration, the setup form and the suggested name all ask here, so they cannot disagree.
/// This file holds no Flutter import.
DeviceFolderNameFault? deviceFolderNameFault(String name) {
  if (name.isEmpty) return DeviceFolderNameFault.empty;
  if (name != name.trim()) return DeviceFolderNameFault.edgeWhitespace;
  final nfc = unorm.nfc(name);
  if (utf8.encode(nfc).length > 255) return DeviceFolderNameFault.tooLong;
  if (nfc == '.' || nfc == '..') return DeviceFolderNameFault.dot;
  if (nfc.contains('/') || nfc.contains(r'\')) {
    return DeviceFolderNameFault.separator;
  }
  if (nfc.runes.any((c) => c < 0x20 || (c >= 0x7f && c <= 0x9f))) {
    return DeviceFolderNameFault.control;
  }
  return null;
}

/// Whether [name] can be a device's folder name: [deviceFolderNameFault] finds nothing.
bool isDeviceFolderName(String name) => deviceFolderNameFault(name) == null;

/// Why [name] would be refused, in words for the person, or null. The form calls it with the
/// name it trimmed, and shows nothing for an empty one (the action just stays off).
String? deviceFolderNameProblem(String name) => switch (deviceFolderNameFault(
  name,
)) {
  null => null,
  DeviceFolderNameFault.empty => 'A name is needed.',
  DeviceFolderNameFault.edgeWhitespace =>
    'A name cannot start or end with a space.',
  DeviceFolderNameFault.tooLong => 'A name can be at most 255 bytes long.',
  DeviceFolderNameFault.dot => 'A name cannot be “.” or “..”.',
  DeviceFolderNameFault.separator => 'A name cannot contain “/” or “\\”.',
  DeviceFolderNameFault.control => 'A name cannot contain control characters.',
};

final _deviceId = RegExp(r'^[A-Za-z0-9][A-Za-z0-9_-]{0,63}$');

/// Whether [id] can be a device's id: it is written to a record and sent as a key, so it is one
/// short token of letters, digits, `-` and `_`, never a path.
bool isDeviceId(String id) => _deviceId.hasMatch(id);
