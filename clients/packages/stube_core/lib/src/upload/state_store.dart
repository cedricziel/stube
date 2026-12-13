/// What the uploader must remember about one item to resume it after a restart.
final class UploadState {
  /// State for the content [blake3] (hex) of [size] bytes under [idempotencyKey]; the
  /// [uploadPath] is set once the server created the upload.
  const UploadState({
    required this.blake3,
    required this.size,
    required this.idempotencyKey,
    this.uploadPath,
  });

  /// The BLAKE3 hash of the content, in lowercase hex.
  final String blake3;

  /// The content's size in bytes.
  final int size;

  /// The `Idempotency-Key` of the creation request.
  final String idempotencyKey;

  /// The server path of the created upload, once known.
  final String? uploadPath;

  /// This state with [uploadPath] set.
  UploadState withUploadPath(String uploadPath) => UploadState(
    blake3: blake3,
    size: size,
    idempotencyKey: idempotencyKey,
    uploadPath: uploadPath,
  );

  @override
  bool operator ==(Object other) =>
      other is UploadState &&
      other.blake3 == blake3 &&
      other.size == size &&
      other.idempotencyKey == idempotencyKey &&
      other.uploadPath == uploadPath;

  @override
  int get hashCode => Object.hash(blake3, size, idempotencyKey, uploadPath);

  // The key and the path identify a server-side upload; neither belongs in a log.
  @override
  String toString() => 'UploadState(size: $size)';
}

/// Durable storage for [UploadState], one entry per item key.
///
/// The uploader saves the key before the request that uses it and the path before the
/// first request to it, so a crash at any point resumes the same upload instead of
/// starting another. The app's ledger implements this.
abstract interface class UploadStateStore {
  /// The state saved for [itemKey], or null.
  Future<UploadState?> load(String itemKey);

  /// Saves [state] for [itemKey], replacing what was there.
  Future<void> save(String itemKey, UploadState state);

  /// Forgets [itemKey].
  Future<void> clear(String itemKey);
}

/// An [UploadStateStore] in memory, for tests and for callers that do not resume
/// across restarts.
class InMemoryUploadStateStore implements UploadStateStore {
  final _states = <String, UploadState>{};

  @override
  Future<UploadState?> load(String itemKey) async => _states[itemKey];

  @override
  Future<void> save(String itemKey, UploadState state) async =>
      _states[itemKey] = state;

  @override
  Future<void> clear(String itemKey) async => _states.remove(itemKey);
}
