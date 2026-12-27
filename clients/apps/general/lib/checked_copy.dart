import 'package:flutter/foundation.dart' show listEquals;
import 'package:flutter/services.dart';
import 'package:stube_core/desktop_folder.dart';
import 'package:stube_core/hashing.dart';
import 'package:stube_core/stube_core.dart';

const _disk = MethodChannel('dev.stube.general/checked');

/// Copy only while the account route that opened the picker remains current.
Future<String> checkedCopy(
  DesktopFolder source,
  FilesNode folder,
  bool Function() active,
) async {
  void check() {
    if (!active()) throw StateError('Stopped');
  }

  Future<T?> disk<T>(String method, [Object? value]) {
    check();
    return _disk.invokeMethod<T>(method, value);
  }

  var verified = 0;
  final warnings = <String>[];
  final visited = {folder.id};

  Future<void> save(FilesNode item, String path) async {
    await disk<void>('create', item.name);
    try {
      await for (final chunk in source.original(item)) {
        await disk<void>('append', Uint8List.fromList(chunk));
      }
      await disk<void>('reopen');
      final hash = Blake3Hasher();
      while (true) {
        final bytes = await disk<Uint8List>('read');
        if (bytes == null) break;
        hash.update(bytes);
      }
      if (hash.finalizeHex() == item.blake3) {
        verified++;
      } else {
        warnings.add('$path — checksum mismatch');
      }
    } finally {
      await _disk.invokeMethod<void>('close');
    }
  }

  Future<void> visit(FilesNode parent, String prefix) async {
    final items = await source.contents(parent.id);
    for (final item in items) {
      check();
      final path = '$prefix${item.name}';
      if (!safeName(item.name, allowHidden: true)) {
        warnings.add('$prefix — unsafe name skipped');
        continue;
      }
      if (!item.managed ||
          !visited.add(item.id) ||
          (item.kind == 'file' && item.blake3 == null)) {
        warnings.add('$path — skipped');
        continue;
      }
      try {
        if (item.kind == 'folder') {
          await disk<void>('enter', item.name);
          try {
            await visit(item, '$path/');
          } finally {
            await _disk.invokeMethod<void>('leave');
          }
        } else {
          await save(item, path);
        }
      } on Exception {
        check();
        warnings.add('$path — could not copy or check');
      }
    }
    check();
    final after = await source.contents(parent.id);
    Object signature(FilesNode n) =>
        (n.id, n.name, n.managed, n.blake3, n.contentVersion);
    if (!listEquals(
      items.map(signature).toList(),
      after.map(signature).toList(),
    )) {
      warnings.add('$prefix — listing changed');
    }
  }

  final name = await disk<String>('choose');
  if (name == null) return 'No copy made.';
  try {
    check();
    if (!(await source.folders()).any(
      (n) => n.id == folder.id && n.name == folder.name,
    )) {
      throw const FormatException();
    }
    await visit(folder, '${folder.name}/');
  } on Exception {
    warnings.add('${folder.name} — could not check the folder');
  } finally {
    await _disk.invokeMethod<void>('finish');
  }
  check();
  return [
    '$name · $verified verified',
    if (warnings.isNotEmpty) 'Incomplete',
    ...warnings,
  ].join('\n');
}
