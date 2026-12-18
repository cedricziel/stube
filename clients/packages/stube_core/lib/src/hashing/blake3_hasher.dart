import 'package:hashlib/hashlib.dart' as hashlib;

/// A streaming BLAKE3 hasher: feed it the bytes of a file in pieces of any size, then
/// read the digest.
///
/// The digest is the standard 256-bit BLAKE3 hash as 64 lowercase hexadecimal
/// characters, the form the server's `/api/v1/blobs/check`, `/api/v1/uploads` and
/// `/api/photos/v1/assets/lookup` take. Memory use is constant: the hasher keeps its
/// chaining state, never the input.
///
/// A hasher is single use. Callers that hash a file in a loop can stop between two
/// [update] calls to cancel; there is nothing to release.
abstract interface class Blake3Hasher {
  /// A new hasher, backed by the pure Dart implementation in `package:hashlib`
  /// (chosen over a native one by a benchmark, design D4 of `photos-share-import`).
  factory Blake3Hasher() = _HashlibBlake3Hasher;

  /// Adds [bytes] to the input. Any length, including zero, and any view of a larger
  /// buffer.
  ///
  /// Throws a [StateError] after [finalizeHex].
  void update(List<int> bytes);

  /// The digest of everything added so far, as 64 lowercase hexadecimal characters.
  ///
  /// Throws a [StateError] when called a second time.
  String finalizeHex();
}

class _HashlibBlake3Hasher implements Blake3Hasher {
  _HashlibBlake3Hasher() : _sink = hashlib.blake3.createSink();

  final hashlib.Blake3Hash _sink;
  bool _finalized = false;

  @override
  void update(List<int> bytes) {
    _requireOpen();
    _sink.add(bytes);
  }

  @override
  String finalizeHex() {
    _requireOpen();
    _finalized = true;
    return _sink.digest().hex();
  }

  void _requireOpen() {
    if (_finalized) {
      throw StateError('This Blake3Hasher already produced its digest.');
    }
  }
}
