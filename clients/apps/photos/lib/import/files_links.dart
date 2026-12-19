import 'package:stube_core/upload.dart';

/// What to do when a live sibling already holds the name (files design D4).
///
/// `replace` is not here: the import never overwrites a file (design D5), so
/// there is no way to send it.
enum OnConflict {
  /// Answer 409 `urn:stube:problem:files:name-conflict`.
  fail('fail'),

  /// Create the file under the next free name.
  rename('rename');

  const OnConflict(this.wire);

  /// The value on the wire.
  final String wire;
}

/// The body of `POST /api/files/v1/files`: a file from a blob the caller holds
/// a claim on.
final class CreateFileRequest {
  /// A request for a file called [name] under [parent] with the bytes of [blob].
  const CreateFileRequest({
    required this.parent,
    required this.name,
    required this.blob,
    required this.mediaType,
    required this.onConflict,
  });

  /// The landing folder's global id.
  final String parent;

  /// The file's name.
  final String name;

  /// The BLAKE3 of the bytes, lowercase hex.
  final String blob;

  /// The media type.
  final String mediaType;

  /// What to do when the name is taken.
  final OnConflict onConflict;

  /// The wire body.
  Map<String, Object?> toJson() => {
    'parent': parent,
    'name': name,
    'blob': blob,
    'media_type': mediaType,
    'on_conflict': onConflict.wire,
  };
}

/// What `POST /files` answered.
sealed class LinkResponse {
  const LinkResponse();
}

/// 201, or the stored response of an earlier request with the same key.
final class LinkCreated extends LinkResponse {
  /// The file now exists as [fileId].
  const LinkCreated(this.fileId);

  /// The new file's global id.
  final String fileId;
}

/// 409 `urn:stube:problem:files:name-conflict`: [existing] is the global id of
/// what holds the name. Its type says whether it is a file or a folder.
final class LinkConflict extends LinkResponse {
  /// The name belongs to [existing].
  const LinkConflict(this.existing);

  /// The global id of the node in the way.
  final String existing;

  /// Whether the node in the way is a folder.
  bool get isFolder => existing.startsWith('stube:files:folder:');
}

/// Any other answer or fault. [failure] is the upload SDK's shape: an
/// [UploadServerFailure] for an error status with its problem type, retry delay
/// and quota scope, an [UploadFailed] for a connection fault, a refused token
/// or a timeout.
final class LinkRejected extends LinkResponse {
  /// The request failed with [failure].
  const LinkRejected(this.failure);

  /// What went wrong.
  final UploadFailure failure;
}

/// A node of the Files tree as the import reads it.
final class LinkedNode {
  /// A node with [id] and [name].
  const LinkedNode({
    required this.id,
    required this.name,
    required this.isFolder,
    this.blake3,
  });

  /// The global id.
  final String id;

  /// The name.
  final String name;

  /// Whether it is a folder.
  final bool isFolder;

  /// The content's BLAKE3 when it is a file that has one.
  final String? blake3;
}

/// The Files calls the link step makes.
abstract interface class FilesLinks {
  /// `POST /api/files/v1/files` with [idempotencyKey] in `Idempotency-Key`.
  /// Never throws for an expected answer.
  Future<LinkResponse> createFile(
    CreateFileRequest request, {
    required String idempotencyKey,
  });

  /// `GET /api/files/v1/nodes/{id}`, or null on 404. Throws `RemoteAccessDenied`
  /// on 403 and `RemoteFailure` on anything it cannot tell from "unknown".
  Future<LinkedNode?> node(String id);

  /// `GET /api/files/v1/folders/{id}/children`, with the same exceptions.
  Future<List<LinkedNode>> children(String folderId);
}
