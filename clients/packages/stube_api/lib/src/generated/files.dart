// GENERATED CODE - DO NOT MODIFY BY HAND.
// Generated from server/openapi.json by stube_api_gen.

// ignore_for_file: type=lint

import 'dart:async';

import '../runtime/stube_client.dart';
import 'models.dart';

class FilesApi {
  const FilesApi(this._client);

  final StubeClient _client;

  /// archiveFolder
  Future<Stream<List<int>>> archiveFolder({required String id}) =>
      _client.getStream('/api/files/v1/folders/${id}/archive');

  /// attachMount
  Future<MountItem> attachMount({required AttachMount body}) =>
      _client.post<MountItem>(
        '/api/files/v1/mounts',
        body: body.toJson(),
        decode: (json) => MountItem.fromJson(json as Map<String, dynamic>),
      );

  /// batchStatNodes
  Future<FilesNodesFound> batchStatNodes({required FilesNodeIds body}) =>
      _client.post<FilesNodesFound>(
        '/api/files/v1/nodes/stat',
        body: body.toJson(),
        decode: (json) =>
            FilesNodesFound.fromJson(json as Map<String, dynamic>),
      );

  /// contactSyncPairing
  Future<void> contactSyncPairing({
    required String id,
    required String pairing,
    required SyncPairingContact body,
  }) => _client.post<void>(
    '/api/files/v1/folders/${id}/sync-pairings/${pairing}/contact',
    body: body.toJson(),
  );

  /// copyNode
  Future<FilesNode> copyNode({
    required String id,
    required FilesCopyRequest body,
  }) => _client.post<FilesNode>(
    '/api/files/v1/nodes/${id}/copy',
    body: body.toJson(),
    decode: (json) => FilesNode.fromJson(json as Map<String, dynamic>),
  );

  /// createFile
  Future<void> createFile() => _client.post<void>('/api/files/v1/files');

  /// createFolder
  Future<void> createFolder() => _client.post<void>('/api/files/v1/folders');

  /// createNotebook
  Future<Notebook> createNotebook({required NewNotebook body}) =>
      _client.post<Notebook>(
        '/api/files/v1/notebooks',
        body: body.toJson(),
        decode: (json) => Notebook.fromJson(json as Map<String, dynamic>),
      );

  /// createSpace
  Future<void> createSpace() => _client.post<void>('/api/files/v1/spaces');

  /// deleteSpace
  Future<void> deleteSpace({required String id}) =>
      _client.delete<void>('/api/files/v1/spaces/${id}');

  /// deleteTrashNode
  Future<PurgeAccepted> deleteTrashNode({required String id}) =>
      _client.delete<PurgeAccepted>(
        '/api/files/v1/trash/${id}',
        decode: (json) => PurgeAccepted.fromJson(json as Map<String, dynamic>),
      );

  /// detachMount
  Future<DetachAccepted> detachMount({required String id}) =>
      _client.delete<DetachAccepted>(
        '/api/files/v1/mounts/${id}',
        decode: (json) => DetachAccepted.fromJson(json as Map<String, dynamic>),
      );

  /// downloadFile
  Future<void> downloadFile({required String id}) =>
      _client.get<void>('/api/files/v1/files/${id}/content');

  /// emptyTrash
  Future<PurgeAccepted> emptyTrash({required String id}) =>
      _client.delete<PurgeAccepted>(
        '/api/files/v1/spaces/${id}/trash',
        decode: (json) => PurgeAccepted.fromJson(json as Map<String, dynamic>),
      );

  /// fileThumbnail
  Future<void> fileThumbnail({required String id, String? size}) =>
      _client.get<void>(
        '/api/files/v1/files/${id}/thumbnail',
        query: {'size': size?.toString()},
      );

  /// getFolderSyncReport
  Future<FolderSyncReport> getFolderSyncReport({required String id}) =>
      _client.get<FolderSyncReport>(
        '/api/files/v1/folders/${id}/sync-report',
        decode: (json) =>
            FolderSyncReport.fromJson(json as Map<String, dynamic>),
      );

  /// getMount
  Future<MountItem> getMount({required String id}) => _client.get<MountItem>(
    '/api/files/v1/mounts/${id}',
    decode: (json) => MountItem.fromJson(json as Map<String, dynamic>),
  );

  /// getPaperwork
  Future<FilePaperwork> getPaperwork({required String id}) =>
      _client.get<FilePaperwork>(
        '/api/files/v1/nodes/${id}/paperwork',
        decode: (json) => FilePaperwork.fromJson(json as Map<String, dynamic>),
      );

  /// getSyncPairing
  Future<SyncPairing> getSyncPairing({
    required String id,
    required String pairing,
  }) => _client.get<SyncPairing>(
    '/api/files/v1/folders/${id}/sync-pairings/${pairing}',
    decode: (json) => SyncPairing.fromJson(json as Map<String, dynamic>),
  );

  /// listAvailableMounts
  Future<AvailableMounts> listAvailableMounts() => _client.get<AvailableMounts>(
    '/api/files/v1/mounts/available',
    decode: (json) => AvailableMounts.fromJson(json as Map<String, dynamic>),
  );

  /// listFileVersions
  Future<FileVersions> listFileVersions({
    required String id,
    String? cursor,
    int? limit,
  }) => _client.get<FileVersions>(
    '/api/files/v1/files/${id}/versions',
    query: {'cursor': cursor?.toString(), 'limit': limit?.toString()},
    decode: (json) => FileVersions.fromJson(json as Map<String, dynamic>),
  );

  /// listFileVersions, all pages.
  Stream<SavedVersion> listFileVersionsAll({
    required String id,
    String? cursor,
    int? limit,
  }) => _client.pages(
    '/api/files/v1/files/${id}/versions',
    query: {'cursor': cursor?.toString(), 'limit': limit?.toString()},
    item: (json) => SavedVersion.fromJson(json as Map<String, dynamic>),
  );

  /// listFolderChildren
  Future<void> listFolderChildren({required String id}) =>
      _client.get<void>('/api/files/v1/folders/${id}/children');

  /// listMounts
  Future<AttachedMounts> listMounts() => _client.get<AttachedMounts>(
    '/api/files/v1/mounts',
    decode: (json) => AttachedMounts.fromJson(json as Map<String, dynamic>),
  );

  /// listNoteTags
  Future<NoteTags> listNoteTags({required String id}) => _client.get<NoteTags>(
    '/api/files/v1/notebooks/${id}/tags',
    decode: (json) => NoteTags.fromJson(json as Map<String, dynamic>),
  );

  /// listNotebooks
  Future<Notebooks> listNotebooks() => _client.get<Notebooks>(
    '/api/files/v1/notebooks',
    decode: (json) => Notebooks.fromJson(json as Map<String, dynamic>),
  );

  /// listNotes
  Future<NotebookNotes> listNotes({
    required String id,
    String? cursor,
    int? limit,
    String? tag,
    String? show,
  }) => _client.get<NotebookNotes>(
    '/api/files/v1/notebooks/${id}/notes',
    query: {
      'cursor': cursor?.toString(),
      'limit': limit?.toString(),
      'tag': tag?.toString(),
      'show': show?.toString(),
    },
    decode: (json) => NotebookNotes.fromJson(json as Map<String, dynamic>),
  );

  /// listNotes, all pages.
  Stream<NotebookEntry> listNotesAll({
    required String id,
    String? cursor,
    int? limit,
    String? tag,
    String? show,
  }) => _client.pages(
    '/api/files/v1/notebooks/${id}/notes',
    query: {
      'cursor': cursor?.toString(),
      'limit': limit?.toString(),
      'tag': tag?.toString(),
      'show': show?.toString(),
    },
    item: (json) => NotebookEntry.fromJson(json as Map<String, dynamic>),
  );

  /// listSpaceChanges
  Future<void> listSpaceChanges({required String id}) =>
      _client.get<void>('/api/files/v1/spaces/${id}/changes');

  /// listSpaces
  Future<void> listSpaces() => _client.get<void>('/api/files/v1/spaces');

  /// listSyncPairings
  Future<SyncPairings> listSyncPairings({required String id}) =>
      _client.get<SyncPairings>(
        '/api/files/v1/folders/${id}/sync-pairings',
        decode: (json) => SyncPairings.fromJson(json as Map<String, dynamic>),
      );

  /// listTrash
  Future<void> listTrash({required String id}) =>
      _client.get<void>('/api/files/v1/spaces/${id}/trash');

  /// nodePath
  Future<void> nodePath({required String id}) =>
      _client.get<void>('/api/files/v1/nodes/${id}/path');

  /// nodesExist
  Future<FilesNodesExist> nodesExist({required FilesNodeIds body}) =>
      _client.post<FilesNodesExist>(
        '/api/files/v1/nodes/exists',
        body: body.toJson(),
        decode: (json) =>
            FilesNodesExist.fromJson(json as Map<String, dynamic>),
      );

  /// noteLinks
  Future<NoteLinks> noteLinks({required String id}) => _client.get<NoteLinks>(
    '/api/files/v1/files/${id}/note-links',
    decode: (json) => NoteLinks.fromJson(json as Map<String, dynamic>),
  );

  /// placeFolderChildren
  Future<FilesPlacedChildren> placeFolderChildren({
    required String id,
    required String ids,
    String? sort,
    String? order,
  }) => _client.get<FilesPlacedChildren>(
    '/api/files/v1/folders/${id}/children/placed',
    query: {
      'ids': ids.toString(),
      'sort': sort?.toString(),
      'order': order?.toString(),
    },
    decode: (json) =>
        FilesPlacedChildren.fromJson(json as Map<String, dynamic>),
  );

  /// removeNotebook
  Future<void> removeNotebook({required String id}) =>
      _client.delete<void>('/api/files/v1/notebooks/${id}');

  /// removePaperwork
  Future<void> removePaperwork({required String id}) =>
      _client.delete<void>('/api/files/v1/nodes/${id}/paperwork');

  /// renameNote
  Future<RenamedNote> renameNote({
    required String id,
    required RenameNote body,
  }) => _client.post<RenamedNote>(
    '/api/files/v1/files/${id}/note-rename',
    body: body.toJson(),
    decode: (json) => RenamedNote.fromJson(json as Map<String, dynamic>),
  );

  /// renameSpace
  Future<void> renameSpace({required String id}) =>
      _client.patch<void>('/api/files/v1/spaces/${id}');

  /// replaceFileContent
  Future<void> replaceFileContent({
    required String id,
    String? ifMatch,
    required Map<String, dynamic> body,
  }) => _client.put<void>(
    '/api/files/v1/files/${id}/content',
    body: body,
    ifMatch: ifMatch,
  );

  /// reportFolderSync
  Future<void> reportFolderSync({
    required String id,
    required FolderObservation body,
  }) => _client.post<void>(
    '/api/files/v1/folders/${id}/sync-report',
    body: body.toJson(),
  );

  /// rescanMount
  Future<RescanAccepted> rescanMount({
    required String id,
    RescanRequest? body,
  }) => _client.post<RescanAccepted>(
    '/api/files/v1/mounts/${id}/scan',
    body: body?.toJson(),
    decode: (json) => RescanAccepted.fromJson(json as Map<String, dynamic>),
  );

  /// restoreFileVersion
  Future<FileVersions> restoreFileVersion({
    required String id,
    required String version,
    String? ifMatch,
  }) => _client.post<FileVersions>(
    '/api/files/v1/files/${id}/versions/${version}/restore',
    ifMatch: ifMatch,
    decode: (json) => FileVersions.fromJson(json as Map<String, dynamic>),
  );

  /// restoreNode
  Future<void> restoreNode({required String id}) =>
      _client.post<void>('/api/files/v1/trash/${id}/restore');

  /// searchFiles
  Future<FilesSearchResponse> searchFiles({
    String? q,
    String? folder,
    String? media,
    String? cursor,
  }) => _client.get<FilesSearchResponse>(
    '/api/files/v1/search',
    query: {
      'q': q?.toString(),
      'folder': folder?.toString(),
      'media': media?.toString(),
      'cursor': cursor?.toString(),
    },
    decode: (json) =>
        FilesSearchResponse.fromJson(json as Map<String, dynamic>),
  );

  /// searchFiles, all pages.
  Stream<FilesSearchItem> searchFilesAll({
    String? q,
    String? folder,
    String? media,
    String? cursor,
  }) => _client.pages(
    '/api/files/v1/search',
    query: {
      'q': q?.toString(),
      'folder': folder?.toString(),
      'media': media?.toString(),
      'cursor': cursor?.toString(),
    },
    item: (json) => FilesSearchItem.fromJson(json as Map<String, dynamic>),
  );

  /// setPaperwork
  Future<FilePaperwork> setPaperwork({
    required String id,
    String? ifMatch,
    required Paperwork body,
  }) => _client.put<FilePaperwork>(
    '/api/files/v1/nodes/${id}/paperwork',
    body: body.toJson(),
    ifMatch: ifMatch,
    decode: (json) => FilePaperwork.fromJson(json as Map<String, dynamic>),
  );

  /// statNode
  Future<void> statNode({required String id}) =>
      _client.get<void>('/api/files/v1/nodes/${id}');

  /// stopSyncPairing
  Future<SyncPairingStop> stopSyncPairing({
    required String id,
    required String pairing,
  }) => _client.post<SyncPairingStop>(
    '/api/files/v1/folders/${id}/sync-pairings/${pairing}/stop',
    decode: (json) => SyncPairingStop.fromJson(json as Map<String, dynamic>),
  );

  /// trashNode
  Future<void> trashNode({required String id}) =>
      _client.delete<void>('/api/files/v1/nodes/${id}');

  /// updateNode
  Future<FilesNode> updateNode({
    required String id,
    required FilesPatchNode body,
  }) => _client.patch<FilesNode>(
    '/api/files/v1/nodes/${id}',
    body: body.toJson(),
    decode: (json) => FilesNode.fromJson(json as Map<String, dynamic>),
  );
}
