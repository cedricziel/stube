import 'package:stube_core/upload.dart';

import 'import_queue.dart';

/// Stores the resumable uploader's state in an import item's own row.
///
/// The item key the uploader passes is the item's id. The upload key and path
/// live in the row, so a restart resumes the same upload. The store never
/// answers with state that does not belong to the row's hashed content, and
/// [save] refuses content the row did not hash; the refusal throws and the
/// uploader reports it as `stateUnavailable`.
final class ImportUploadStateStore implements UploadStateStore {
  /// A store over the items of [queue].
  ImportUploadStateStore(this._queue);

  final ImportQueue _queue;

  /// The saved state, or null when nothing usable is saved: no such item, no
  /// hash yet, or no upload key. The path may be absent: the key is saved
  /// before the server creates the upload.
  @override
  Future<UploadState?> load(String itemKey) async {
    final row = await _queue.item(itemKey);
    final blake3 = row?.blake3;
    final key = row?.uploadKey;
    if (row == null || blake3 == null || key == null) return null;
    return UploadState(
      blake3: blake3,
      size: row.size,
      idempotencyKey: key,
      uploadPath: row.uploadPath,
    );
  }

  @override
  Future<void> save(String itemKey, UploadState state) =>
      _queue.saveUploadState(
        itemKey,
        blake3: state.blake3,
        size: state.size,
        key: state.idempotencyKey,
        path: state.uploadPath,
      );

  @override
  Future<void> clear(String itemKey) => _queue.clearUploadState(itemKey);
}
