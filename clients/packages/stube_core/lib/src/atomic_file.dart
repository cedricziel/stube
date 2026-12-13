import 'dart:io';
import 'dart:math';

/// Replaces [file] with [contents] so a reader sees the old or the new file,
/// never a half-written one.
///
/// The bytes go to a uniquely named temp file next to [file] and are flushed
/// (fsync) before the rename; a failed write removes its temp file and leaves
/// [file] as it was.
Future<void> writeFileAtomically(File file, String contents) async {
  await file.parent.create(recursive: true);
  final random = Random.secure();
  final suffix = [
    for (var i = 0; i < 8; i++)
      random.nextInt(256).toRadixString(16).padLeft(2, '0'),
  ].join();
  final temp = File('${file.path}.$suffix.tmp');
  var renamed = false;
  try {
    final handle = await temp.open(mode: FileMode.writeOnly);
    try {
      await handle.writeString(contents);
      await handle.flush();
    } finally {
      await handle.close();
    }
    await temp.rename(file.path);
    renamed = true;
  } finally {
    if (!renamed && await temp.exists()) {
      await temp.delete();
    }
  }
}
