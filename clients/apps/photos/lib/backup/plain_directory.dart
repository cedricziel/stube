// One way to open a directory the app owns without being led out of it by a link.

import 'dart:io';

/// The directory at [path], spelled without trailing separators or `.` segments, or null when
/// that is not a real directory: missing, a file, or a symbolic link.
///
/// A path that ends in a separator or `.` makes the system resolve a link at its end, so the
/// check `lstat` makes would see the link's target. Dropping those endings first makes the
/// check and every later operation (listing, joining a name) act on the very same path, which
/// is the link itself when there is one. Nothing is resolved.
///
/// A link further up the path, and a `..` segment, are not looked at.
Future<Directory?> plainDirectory(String path) async {
  final spelled = plainPath(path);
  if (await FileSystemEntity.type(spelled, followLinks: false) !=
      FileSystemEntityType.directory) {
    return null;
  }
  return Directory(spelled);
}

/// [path] without trailing separators or `.` segments, so that joining a name onto it and
/// checking it with `lstat` name the same entry.
String plainPath(String path) {
  const separator = '/';
  var spelled = path;
  while (true) {
    var shorter = spelled;
    while (shorter.length > 1 && shorter.endsWith(separator)) {
      shorter = shorter.substring(0, shorter.length - 1);
    }
    if (shorter.endsWith('$separator.')) {
      shorter = shorter.substring(0, shorter.length - 2);
      if (shorter.isEmpty) shorter = separator;
    }
    if (shorter == spelled) return spelled;
    spelled = shorter;
  }
}
