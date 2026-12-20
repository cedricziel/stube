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
/// A file that is not a plain file (a link, a directory, nothing) is never read:
/// the item is reported as unreadable, as if it had changed.
final class StagedFiles implements StagedSource, StagedUploadSources {
  /// Reads from [area]'s batch directories.
  const StagedFiles(this.area);

  /// The area the files are staged in.
  final StagingArea area;

  File _file(ImportItemRow item) =>
      File('${area.accountDirectory.path}/${item.batchId}/${item.stagedName}');

  bool _plain(File file) =>
      FileSystemEntity.typeSync(file.path, followLinks: false) ==
      FileSystemEntityType.file;

  @override
  Future<PieceReader> open(ImportItemRow item) async {
    final file = _file(item);
    if (!_plain(file)) return _Reader(const Stream.empty());
    return _Reader(file.openRead());
  }

  @override
  UploadSource of(ImportItemRow item) => _Source(_file(item), _plain);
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
  const _Source(this._file, this._plain);

  final File _file;
  final bool Function(File) _plain;

  @override
  Stream<List<int>> open(int offset, int length) {
    if (length == 0) return const Stream.empty();
    if (!_plain(_file)) {
      return Stream.error(const FileSystemException('not a plain file'));
    }
    return _file.openRead(offset, offset + length);
  }
}
