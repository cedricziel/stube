/// Where the bytes of one upload come from, such as a file on the device.
///
/// The uploader opens it lazily, once per request, and cancels the stream it gets
/// when the request ends, so an implementation may hold a file handle for exactly that
/// long. The caller, not the uploader, computes the BLAKE3 hash and the size.
abstract interface class UploadSource {
  /// The [length] bytes that start at [offset], as a stream that is not read until it is
  /// listened to.
  Stream<List<int>> open(int offset, int length);
}
