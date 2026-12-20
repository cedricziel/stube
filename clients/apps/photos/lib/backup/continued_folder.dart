// A Files file id exactly as `stube-files` answers it and the client reads it
// (`FilesNode.parse`): `stube:files:file:` and a lowercase hyphenated UUID in groups of
// 8-4-4-4-12.
final _fileGlobalId = RegExp(
  r'^stube:files:file:[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$',
);

/// Whether [id] is a Files file id.
bool isFilesFileId(String id) => _fileGlobalId.hasMatch(id);

/// A file the chosen folder already holds with some content (mobile-apps 17.2).
final class KnownFile {
  /// The file [fileId], a Files file id ([ArgumentError] otherwise; the message never repeats
  /// it). [name] is the name the file has on the server, when the source knows it; the ledger
  /// then records that name and not the one the app would have given the resource.
  KnownFile({required this.fileId, this.name}) {
    if (!isFilesFileId(fileId)) throw ArgumentError('not a Files file id');
    if (name != null && name!.isEmpty) throw ArgumentError('empty file name');
  }

  /// The file's Files id.
  final String fileId;

  /// The file's own name on the server, if known.
  final String? name;
}

/// The folder a continued backup carries on in, as the stage pass sees it.
final class ContinuedFolder {
  /// The device's folder [folderId] and [knownFile], what it holds for a BLAKE3 hex of content
  /// (`null` when nothing).
  const ContinuedFolder({required this.folderId, required this.knownFile});

  /// The Files folder the pass was started for; the device must still have it as its folder
  /// when a match is written.
  final String folderId;

  /// The file of the folder with this content, if there is one.
  final Future<KnownFile?> Function(String blake3) knownFile;
}
