import 'dart:async';
import 'dart:io';

import 'package:stube_core/upload.dart';

import 'import_planner.dart';
import 'import_queue.dart';
import 'import_uploader.dart';
import 'staging_area.dart';

/// Reads the staged copies of an account's items: the one place that turns an
/// item row into a file under the [StagingArea], for hashing and for upload.
///
/// Nothing reached through a link is ever read, at any level of the path: a
/// link in place of the server, account or batch directory or of the file is
/// refused, and the item is reported as unreadable, as if it had changed.
final class StagedFiles implements StagedSource, StagedUploadSources {
  /// Reads from [area]'s batch directories.
  const StagedFiles(this.area);

  /// The area the files are staged in.
  final StagingArea area;

  // The staged file of [item], or null when the path to it is not what staging
  // made: the server and account directories are what the area expects
  // ([StagingArea.directoriesAreSafe]), the batch directory is a real directory
  // and the file a plain file, none of them a link. Asked again at every open,
  // so a tree replaced after the item was hashed is not read for the upload. A
  // link planted between this look and the open is not defended against (the
  // same limit as the staging area itself).
  File? _safe(ImportItemRow item) {
    if (!_name(item.batchId) || !_name(item.stagedName)) return null;
    if (!area.directoriesAreSafe) return null;
    final directory = '${area.accountDirectory.path}/${item.batchId}';
    if (FileSystemEntity.typeSync(directory, followLinks: false) !=
        FileSystemEntityType.directory) {
      return null;
    }
    final file = File('$directory/${item.stagedName}');
    return FileSystemEntity.typeSync(file.path, followLinks: false) ==
            FileSystemEntityType.file
        ? file
        : null;
  }

  static bool _name(String s) =>
      s.isNotEmpty && s != '.' && s != '..' && !s.contains(RegExp(r'[/\\]'));

  /// Deletes the staged copy of [item] and nothing else: the same safe path as a read, so a link or
  /// a path outside the account's staging is never followed. True when the copy is gone (or was
  /// not there), false when the path is not what staging made or the delete failed.
  Future<bool> delete(ImportItemRow item) async {
    final file = _safe(item);
    if (file == null) return !_present(item);
    try {
      await file.delete();
      return true;
    } on FileSystemException {
      return false;
    }
  }

  // Whether something sits at the item's path that is not a plain file made by staging.
  bool _present(ImportItemRow item) =>
      _name(item.batchId) &&
      _name(item.stagedName) &&
      FileSystemEntity.typeSync(
            '${area.accountDirectory.path}/${item.batchId}/${item.stagedName}',
            followLinks: false,
          ) !=
          FileSystemEntityType.notFound;

  @override
  Future<PieceReader> open(ImportItemRow item) async {
    final file = _safe(item);
    return _Reader(file == null ? const Stream.empty() : file.openRead());
  }

  @override
  UploadSource of(ImportItemRow item) => _Source(() => _safe(item));
}

final class _Reader implements PieceReader {
  _Reader(Stream<List<int>> stream) : _iterator = StreamIterator(stream);

  final StreamIterator<List<int>> _iterator;

  @override
  Future<List<int>?> read() async =>
      await _iterator.moveNext() ? _iterator.current : null;

  @override
  Future<void> close() => _iterator.cancel();
}

final class _Source implements UploadSource {
  const _Source(this._file);

  final File? Function() _file;

  @override
  Stream<List<int>> open(int offset, int length) {
    if (length == 0) return const Stream.empty();
    final file = _file();
    if (file == null) {
      return Stream.error(const FileSystemException('not a plain file'));
    }
    return file.openRead(offset, offset + length);
  }
}
