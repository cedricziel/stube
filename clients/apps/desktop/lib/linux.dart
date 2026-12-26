part of 'stube.dart';

// Linux glibc. Pin the directory descriptor while opening or replacing a leaf.
// O_NOFOLLOW also applies to the leaf and O_NONBLOCK protects against FIFOs.
final _libc = DynamicLibrary.process();
final _open = _libc
    .lookupFunction<
      Int32 Function(Int32, Pointer<Utf8>, Int32),
      int Function(int, Pointer<Utf8>, int)
    >('openat');
final _close = _libc.lookupFunction<Int32 Function(Int32), int Function(int)>(
  'close',
);
final _rename = _libc
    .lookupFunction<
      Int32 Function(Int32, Pointer<Utf8>, Int32, Pointer<Utf8>, Uint32),
      int Function(int, Pointer<Utf8>, int, Pointer<Utf8>, int)
    >('renameat2');
final _stat = _libc
    .lookupFunction<
      Int32 Function(Int32, Pointer<Utf8>, Int32, Uint32, Pointer<Uint8>),
      int Function(int, Pointer<Utf8>, int, int, Pointer<Uint8>)
    >('statx');
final _fsync = _libc.lookupFunction<Int32 Function(Int32), int Function(int)>(
  'fsync',
);
void _flush(Directory dir) => _pinned(dir, (fd, arena) {
  if (_fsync(fd) != 0) throw StateError('Cannot persist directory');
});
const _cwd = -100;
const _noFollow = 0x20000;
const _directoryFlag = 0x10000;
const _nonBlock = 0x800;

T _pinned<T>(Directory dir, T Function(int, Arena) action) => using((arena) {
  var fd = _open(_cwd, '/'.toNativeUtf8(allocator: arena), _directoryFlag);
  try {
    for (final part
        in dir.absolute.path.split('/').where((part) => part.isNotEmpty)) {
      if (part == '..') throw StateError('Unsafe directory');
      final next = _open(
        fd,
        part.toNativeUtf8(allocator: arena),
        _directoryFlag | _noFollow,
      );
      if (next < 0) throw StateError('Folder missing or linked');
      _close(fd);
      fd = next;
    }
    return action(fd, arena);
  } finally {
    _close(fd);
  }
});

List<int>? _read(Directory dir, String name) => _pinned(dir, (parent, arena) {
  if (!safeName(name)) return null;
  final fd = _open(
    parent,
    name.toNativeUtf8(allocator: arena),
    _noFollow | _nonBlock,
  );
  if (fd < 0) return null;
  try {
    // Linux statx has a fixed layout independent of libc's struct stat.
    final stat = arena<Uint8>(256);
    if (_stat(fd, ''.toNativeUtf8(allocator: arena), 0x1000, 0x7ff, stat) !=
            0 ||
        stat.cast<Uint16>()[14] & 0xf000 != 0x8000 ||
        stat.cast<Uint32>()[4] != 1 ||
        stat.cast<Uint64>()[5] > 16 * 1024 * 1024) {
      return null;
    }
    final file = File('/proc/self/fd/$fd').openSync();
    try {
      final size = stat.cast<Uint64>()[5];
      final bytes = file.readSync(size + 1);
      return bytes.length == size ? bytes : null;
    } finally {
      file.closeSync();
    }
  } finally {
    _close(fd);
  }
});

/// Publish a verified download using RENAME_NOREPLACE or RENAME_EXCHANGE.
/// The displaced inode survives a crash or a late local write.
Directory install(
  Directory directory,
  String name,
  List<int> bytes, {
  Directory? recovery,
  Directory? staging,
}) {
  if (!safeName(name)) throw StateError('Invalid name');
  final exchange = recovery != null;
  final work =
      recovery ?? (staging ?? directory.parent).createTempSync('.incoming-');
  final temp = File('${work.path}/$name')..writeAsBytesSync(bytes, flush: true);
  _pinned(directory, (parent, arena) {
    if (_rename(
          _cwd,
          temp.path.toNativeUtf8(allocator: arena),
          parent,
          name.toNativeUtf8(allocator: arena),
          exchange ? 2 : 1,
        ) !=
        0) {
      if (!exchange) work.deleteSync(recursive: true);
      throw StateError('Cannot safely install');
    }
  });
  _flush(directory);
  if (!exchange) {
    work.deleteSync();
  } else {
    _flush(work);
  }
  return work;
}

// Files compares sibling names by NFC, full case folding, then NFC again.
final _glib = DynamicLibrary.open('libglib-2.0.so.0');
final _normalize = _glib
    .lookupFunction<
      Pointer<Utf8> Function(Pointer<Utf8>, IntPtr, Int32),
      Pointer<Utf8> Function(Pointer<Utf8>, int, int)
    >('g_utf8_normalize');
final _fold = _glib
    .lookupFunction<
      Pointer<Utf8> Function(Pointer<Utf8>, IntPtr),
      Pointer<Utf8> Function(Pointer<Utf8>, int)
    >('g_utf8_casefold');
final _free = _glib
    .lookupFunction<Void Function(Pointer<Utf8>), void Function(Pointer<Utf8>)>(
      'g_free',
    );
final _defined = _glib
    .lookupFunction<Int32 Function(Uint32), int Function(int)>(
      'g_unichar_isdefined',
    );
String _unicode(String name, {bool fold = false}) => using((arena) {
  if (name.runes.any((rune) => _defined(rune) == 0)) {
    throw StateError(
      'Name uses characters unsupported by this Linux Unicode version. Review names before syncing.',
    );
  }
  final nfc = _normalize(name.toNativeUtf8(allocator: arena), -1, 1);
  arena.onReleaseAll(() => _free(nfc));
  if (!fold) return nfc.toDartString();
  final folded = _fold(nfc, -1);
  arena.onReleaseAll(() => _free(folded));
  return _unicode(folded.toDartString());
});
String _nameKey(String name) => _unicode(name, fold: true);

final _mkdir = _libc
    .lookupFunction<
      Int32 Function(Int32, Pointer<Utf8>, Uint32),
      int Function(int, Pointer<Utf8>, int)
    >('mkdirat');

Directory _newDestination(Directory parent, String name) {
  if (!safeName(name) || name != _unicode(name)) {
    throw StateError('Invalid local name');
  }
  _pinned(parent, (fd, arena) {
    // mkdirat fails on every existing entry, including dangling links.
    const ownerOnly = 0x1c0; // 0700
    if (_mkdir(fd, name.toNativeUtf8(allocator: arena), ownerOnly) != 0) {
      throw StateError('Cannot create a new private folder');
    }
  });
  _flush(parent);
  return Directory('${parent.path}/$name');
}

String _identity(Directory dir) => _pinned(dir, (fd, arena) {
  final stat = arena<Uint8>(256);
  if (_stat(fd, ''.toNativeUtf8(allocator: arena), 0x1000, 0x7ff, stat) != 0 ||
      stat.cast<Uint16>()[14] & 63 != 0) {
    throw StateError('Private folder required');
  }
  // statx device major/minor and inode identify this directory across restarts.
  final words = stat.cast<Uint32>();
  return '${words[34]}:${words[35]}:${stat.cast<Uint64>()[4]}';
});
