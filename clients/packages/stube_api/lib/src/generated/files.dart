// GENERATED CODE - DO NOT MODIFY BY HAND.
// Generated from server/openapi.json by stube_api_gen.

// ignore_for_file: type=lint

import '../runtime/stube_client.dart';

class FilesApi {
  const FilesApi(this._client);

  final StubeClient _client;

  /// createSpace
  Future<void> createSpace() => _client.post<void>('/api/files/v1/spaces');

  /// deleteSpace
  Future<void> deleteSpace({required String id}) =>
      _client.delete<void>('/api/files/v1/spaces/${id}');

  /// listFolderChildren
  Future<void> listFolderChildren({required String id}) =>
      _client.get<void>('/api/files/v1/folders/${id}/children');

  /// listSpaces
  Future<void> listSpaces() => _client.get<void>('/api/files/v1/spaces');

  /// renameSpace
  Future<void> renameSpace({required String id}) =>
      _client.patch<void>('/api/files/v1/spaces/${id}');
}
