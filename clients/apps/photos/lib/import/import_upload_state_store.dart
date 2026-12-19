import 'package:stube_core/upload.dart';

import 'import_queue.dart';

/// Stores the resumable uploader's state in an import item's own row.
///
/// The item key the uploader passes is the item's create key, the one the step
/// began with, not its id: the key names the item *as the step found it*. A
/// restage draws a new create key and drops the upload state, so a load, save
/// or clear that a call makes after the restage finds no item and touches
/// nothing of the replacement, same bytes or not. The upload key and path live
/// in the row, so a restart resumes the same upload. The store never answers
/// with state that does not belong to the row's hashed content, and [save]
/// refuses content the row did not hash, or an item that is gone; the refusal
/// throws and the uploader reports it as `stateUnavailable`.
final class ImportUploadStateStore implements UploadStateStore {
  /// A store over the items of [queue].
  ImportUploadStateStore(this._queue);

  final ImportQueue _queue;

  /// The saved state, or null when nothing usable is saved: no item with that
  /// create key, no hash yet, or no upload key. The path may be absent: the key
  /// is saved before the server creates the upload.
  @override
  Future<UploadState?> load(String itemKey) async {
    final saved = await _queue.uploadStateFor(itemKey);
    if (saved == null) return null;
    return UploadState(
      blake3: saved.blake3,
      size: saved.size,
      idempotencyKey: saved.key,
      uploadPath: saved.path,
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
