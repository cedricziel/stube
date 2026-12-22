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

  /// The media type the platform gave: one concrete type, or empty or a whole family when it
  /// could not say (see [wireMediaType]).
  final String mediaType;

  /// What goes on the wire: the type when it is one concrete type, else none, so the server
  /// decides by the file's name. A family such as `image/*` is never sent: the server would keep
  /// it and the library would not take the file.
  String? get wireMediaType {
    final type = mediaType.trim();
    if (type.isEmpty || type.startsWith('*') || type.endsWith('/*')) {
      return null;
    }
    return type;
  }

  /// What to do when the name is taken.
  final OnConflict onConflict;

  /// The wire body.
  Map<String, Object?> toJson() => {
    'parent': parent,
    'name': name,
    'blob': blob,
    'media_type': ?wireMediaType,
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
    this.parent,
  });

  /// The global id.
  final String id;

  /// The name.
  final String name;

  /// Whether it is a folder.
  final bool isFolder;

  /// The content's BLAKE3 when it is a file that has one.
  final String? blake3;

  /// The global id of the folder it visibly sits in, or null when the answer
  /// says none or none is visible. A null parent proves no membership.
  final String? parent;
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
  ///
  /// The node says where it sits ([LinkedNode.parent]); it is never judged
  /// here, whoever asked decides whether that is where it must be.
  Future<LinkedNode?> node(String id);

  /// One page of `GET /api/files/v1/folders/{id}/children`, from [cursor] (the
  /// first page when null), with the same exceptions. Callers that need the
  /// whole listing use [allChildren].
  Future<ChildrenPage> children(String folderId, {String? cursor});
}

/// One page of a folder's children.
final class ChildrenPage {
  /// A page of [nodes]. [next] is the cursor of the following page, null on
  /// the last. [truncated] says the server cut the listing short without a
  /// cursor to go on from.
  const ChildrenPage(this.nodes, {this.next, this.truncated = false});

  /// The nodes of this page.
  final List<LinkedNode> nodes;

  /// The cursor of the next page; null when this is the last.
  final String? next;

  /// Whether the listing was cut short with no way to continue.
  final bool truncated;
}

/// A folder listing that could not be read to its end: the last page was never
/// reached (a truncated answer, or more pages than [maxChildrenPages]). What it
/// does not show is unknown, never "not there".
final class ListingIncomplete implements Exception {
  /// An incomplete listing.
  const ListingIncomplete();

  @override
  String toString() => 'ListingIncomplete';
}

/// The most pages [allChildren] follows.
const int maxChildrenPages = 50;

/// Every child of [folderId], following the cursor to the last page, at most
/// [maxPages] pages. A page that fails throws what [FilesLinks.children]
/// throws; a truncated listing or one longer than the bound throws
/// [ListingIncomplete]. A partial list is never returned.
Future<List<LinkedNode>> allChildren(
  FilesLinks files,
  String folderId, {
  int maxPages = maxChildrenPages,
}) async {
  final all = <LinkedNode>[];
  String? cursor;
  for (var page = 0; page < maxPages; page++) {
    final answer = await files.children(folderId, cursor: cursor);
    if (answer.truncated) throw const ListingIncomplete();
    all.addAll(answer.nodes);
    cursor = answer.next;
    if (cursor == null) return all;
  }
  throw const ListingIncomplete();
}
