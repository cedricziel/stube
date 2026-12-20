import 'dart:convert' show utf8;

import 'package:unorm_dart/unorm_dart.dart' as unorm;

/// Whether [name] can be a device's folder name in `Photos/<name>`: the rules of the setup form
/// and of the Files API (`Name::parse`). It is already trimmed (no leading or trailing
/// whitespace), not empty, 1 to 255 bytes of UTF-8 once in NFC, not `.` or `..`, and holds no
/// `/`, `\`, NUL or control character.
bool isDeviceFolderName(String name) {
  if (name.isEmpty || name != name.trim()) return false;
  final nfc = unorm.nfc(name);
  if (utf8.encode(nfc).length > 255) return false;
  if (nfc == '.' || nfc == '..') return false;
  if (nfc.contains('/') || nfc.contains(r'\')) return false;
  return !nfc.runes.any((c) => c < 0x20 || (c >= 0x7f && c <= 0x9f));
}

final _deviceId = RegExp(r'^[A-Za-z0-9][A-Za-z0-9_-]{0,63}$');

/// Whether [id] can be a device's id: it is written to a record and sent as a key, so it is one
/// short token of letters, digits, `-` and `_`, never a path.
bool isDeviceId(String id) => _deviceId.hasMatch(id);
