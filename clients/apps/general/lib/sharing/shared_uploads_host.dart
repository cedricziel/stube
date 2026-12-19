/// One shared file after Hub uploaded it: what a module needs to claim it, and nothing of
/// the phone (no path, address or bytes).
final class SharedUpload {
  /// A finished upload.
  const SharedUpload({
    required this.name,
    required this.type,
    required this.blake3,
    required this.size,
    required this.claimExpiresAt,
    this.uploadId,
  });

  /// The file's name for the person to read; no separator or control character.
  final String name;

  /// The file's type, such as `application/pdf`.
  final String type;

  /// The BLAKE3 of the bytes, 64 lowercase hexadecimal characters.
  final String blake3;

  /// The size in bytes.
  final int size;

  /// When the account's claim on the uploaded content lapses.
  final DateTime claimExpiresAt;

  /// The server's id of the upload; null when the server already held the content and nothing
  /// was sent.
  final String? uploadId;

  @override
  String toString() => 'SharedUpload(size: $size)';
}

/// Uploads Hub finished for one share, for one module route in one household.
final class SharedUploadsHandoff {
  /// A hand-off of [uploads] to the module's [path].
  const SharedUploadsHandoff({
    required this.moduleId,
    required this.path,
    required this.householdId,
    required this.uploads,
  });

  /// The module that takes the share, such as `files`.
  final String moduleId;

  /// The module's own route for it, such as `/save`.
  final String path;

  /// The household the uploads belong to.
  final String householdId;

  /// The finished uploads, in the order they were shared.
  final List<SharedUpload> uploads;

  @override
  String toString() => 'SharedUploadsHandoff($moduleId, ${uploads.length})';
}

/// The one place a finished share leaves the Android intake (mobile-apps task 26.2).
///
/// The shell's own host (`HostedUploadsHost`) hands the claims to a hosted module's page through
/// web contract 1.3.0 (amendment A18); a test passes a fake. A host never receives bytes, a path
/// or a URI.
abstract interface class SharedUploadsHost {
  /// Whether the module can take completed uploads at [path] in the household [manifest]
  /// describes (`GET /ui/manifest`). Asked before anything is copied or uploaded, so a share is
  /// never uploaded for nothing.
  bool accepts(Map<String, Object?> manifest, String moduleId, String path);

  /// Takes the finished [handoff] and shows the module's route; false when it could not, in which
  /// case nothing was shown and the same uploads may be offered again.
  Future<bool> receive(SharedUploadsHandoff handoff);
}
