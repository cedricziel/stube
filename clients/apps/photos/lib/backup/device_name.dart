import 'dart:convert' show utf8;

import 'package:flutter/foundation.dart'
    show TargetPlatform, defaultTargetPlatform;
import 'package:unorm_dart/unorm_dart.dart' as unorm;

/// Why [name], trimmed and not empty, would be refused as a Files folder name, or null.
///
/// The rules of the Files API (`Name::parse`): NFC, 1 to 255 bytes of UTF-8, not `.` or `..`, no
/// `/`, `\`, NUL or control characters. The setup form and [suggestedDeviceName] both ask here,
/// so what is suggested is always what the form accepts.
String? deviceFolderNameProblem(String name) {
  final nfc = unorm.nfc(name);
  if (utf8.encode(nfc).length > 255) {
    return 'A name can be at most 255 bytes long.';
  }
  if (nfc == '.' || nfc == '..') return 'A name cannot be “.” or “..”.';
  if (nfc.contains('/') || nfc.contains('\\')) {
    return 'A name cannot contain “/” or “\\”.';
  }
  if (nfc.runes.any(_isControl)) {
    return 'A name cannot contain control characters.';
  }
  return null;
}

bool _isControl(int c) => c < 0x20 || (c >= 0x7f && c <= 0x9f);

/// The longest suggestion, in characters: a folder name a person reads, not the API's limit.
const _longest = 60;

/// A name to suggest for this phone's backup folder, which the person can change.
///
/// [model] is the phone's model as the platform names it ("Pixel 8"), with its [manufacturer] if
/// known. It must be the model, never a name the owner gave the phone, never a serial number or
/// another identifier. The name is cleaned (control characters and slashes become spaces,
/// whitespace is collapsed, NFC) and cut to a length a person can read. When there is no usable
/// model, or it does not pass [deviceFolderNameProblem], the platform is named instead; this
/// never throws and never returns a name the form would refuse.
String suggestedDeviceName({
  String? manufacturer,
  String? model,
  TargetPlatform? platform,
}) {
  final named = _fromModel(manufacturer, model);
  if (named != null) return named;
  return switch (platform ?? defaultTargetPlatform) {
    TargetPlatform.android => 'Android device',
    TargetPlatform.iOS => 'iOS device',
    _ => 'This device',
  };
}

String? _fromModel(String? manufacturer, String? model) {
  final type = _clean(model ?? '');
  if (type.isEmpty) return null;
  var maker = _clean(manufacturer ?? '');
  if (maker == maker.toLowerCase() && maker.isNotEmpty) {
    maker = maker[0].toUpperCase() + maker.substring(1);
  }
  final whole =
      maker.isEmpty || type.toLowerCase().startsWith(maker.toLowerCase())
      ? type
      : '$maker $type';
  final name = String.fromCharCodes(whole.runes.take(_longest)).trim();
  if (name.isEmpty || deviceFolderNameProblem(name) != null) return null;
  return name;
}

String _clean(String value) {
  final spaced = String.fromCharCodes(
    unorm
        .nfc(value)
        .runes
        .map((c) => _isControl(c) || c == 0x2f || c == 0x5c ? 0x20 : c),
  );
  return spaced.split(RegExp(r'\s+')).where((w) => w.isNotEmpty).join(' ');
}
