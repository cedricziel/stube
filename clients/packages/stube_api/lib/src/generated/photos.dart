// GENERATED CODE - DO NOT MODIFY BY HAND.
// Generated from server/openapi.json by stube_api_gen.

// ignore_for_file: type=lint

import 'dart:async';

import '../runtime/stube_client.dart';
import 'models.dart';

class PhotosApi {
  const PhotosApi(this._client);

  final StubeClient _client;

  /// addAlbumAssets
  Future<PhotosAddedAssets> addAlbumAssets({
    required String id,
    required PhotosAddAssets body,
  }) => _client.post<PhotosAddedAssets>(
    '/api/photos/v1/albums/${id}/assets',
    body: body.toJson(),
    decode: (json) => PhotosAddedAssets.fromJson(json as Map<String, dynamic>),
  );

  /// assignFace
  Future<PhotosAssetFace> assignFace({
    required String id,
    required PhotosAssignFace body,
  }) => _client.put<PhotosAssetFace>(
    '/api/photos/v1/faces/${id}/person',
    body: body.toJson(),
    decode: (json) => PhotosAssetFace.fromJson(json as Map<String, dynamic>),
  );

  /// createAlbum
  Future<PhotosAlbum> createAlbum({
    String? ifMatch,
    required PhotosNewAlbum body,
  }) => _client.post<PhotosAlbum>(
    '/api/photos/v1/albums',
    body: body.toJson(),
    ifMatch: ifMatch,
    decode: (json) => PhotosAlbum.fromJson(json as Map<String, dynamic>),
  );

  /// createDownload
  Future<PhotosDownload> createDownload({
    required PhotosDownloadRequest body,
  }) => _client.post<PhotosDownload>(
    '/api/photos/v1/downloads',
    body: body.toJson(),
    decode: (json) => PhotosDownload.fromJson(json as Map<String, dynamic>),
  );

  /// deleteAlbum
  Future<void> deleteAlbum({required String id}) =>
      _client.delete<void>('/api/photos/v1/albums/${id}');

  /// deleteAllFaces
  Future<PhotosFacesDeletion> deleteAllFaces() =>
      _client.delete<PhotosFacesDeletion>(
        '/api/photos/v1/faces',
        decode: (json) =>
            PhotosFacesDeletion.fromJson(json as Map<String, dynamic>),
      );

  /// deleteLeftBehindAlbum
  Future<void> deleteLeftBehindAlbum({required String id}) =>
      _client.delete<void>('/api/photos/v1/albums/left-behind/${id}');

  /// deletePerson
  Future<void> deletePerson({required String id}) =>
      _client.delete<void>('/api/photos/v1/persons/${id}');

  /// getAlbum
  Future<PhotosAlbum> getAlbum({required String id}) =>
      _client.get<PhotosAlbum>(
        '/api/photos/v1/albums/${id}',
        decode: (json) => PhotosAlbum.fromJson(json as Map<String, dynamic>),
      );

  /// getAlbumSuggestion
  Future<PhotosAlbumSuggestion> getAlbumSuggestion() =>
      _client.get<PhotosAlbumSuggestion>(
        '/api/photos/v1/album-handoff',
        decode: (json) =>
            PhotosAlbumSuggestion.fromJson(json as Map<String, dynamic>),
      );

  /// getAsset
  Future<PhotosAsset> getAsset({required String id, bool? includeHidden}) =>
      _client.get<PhotosAsset>(
        '/api/photos/v1/assets/${id}',
        query: {'include_hidden': includeHidden?.toString()},
        decode: (json) => PhotosAsset.fromJson(json as Map<String, dynamic>),
      );

  /// getAssetMotion
  Future<Stream<List<int>>> getAssetMotion({
    required String id,
    bool? includeHidden,
  }) => _client.getStream(
    '/api/photos/v1/assets/${id}/motion',
    query: {'include_hidden': includeHidden?.toString()},
  );

  /// getAssetOriginal
  Future<Stream<List<int>>> getAssetOriginal({
    required String id,
    bool? includeHidden,
  }) => _client.getStream(
    '/api/photos/v1/assets/${id}/original',
    query: {'include_hidden': includeHidden?.toString()},
  );

  /// getAssetThumbnail
  Future<Stream<List<int>>> getAssetThumbnail({
    required String id,
    required String variant,
    String? v,
    bool? includeHidden,
  }) => _client.getStream(
    '/api/photos/v1/assets/${id}/thumbnail/${variant}',
    query: {'v': v?.toString(), 'include_hidden': includeHidden?.toString()},
  );

  /// getFaceThumbnail
  Future<Stream<List<int>>> getFaceThumbnail({required String id, int? size}) =>
      _client.getStream(
        '/api/photos/v1/faces/${id}/thumbnail',
        query: {'size': size?.toString()},
      );

  /// getMapBasemap
  Future<Stream<List<int>>> getMapBasemap() =>
      _client.getStream('/api/photos/v1/map/basemap');

  /// getPerson
  Future<PhotosPerson> getPerson({required String id}) =>
      _client.get<PhotosPerson>(
        '/api/photos/v1/persons/${id}',
        decode: (json) => PhotosPerson.fromJson(json as Map<String, dynamic>),
      );

  /// getPhotosStatus
  Future<PhotosStatus> getPhotosStatus() => _client.get<PhotosStatus>(
    '/api/photos/v1/status',
    decode: (json) => PhotosStatus.fromJson(json as Map<String, dynamic>),
  );

  /// getTimelineBucket
  Future<PhotosTimelineBucketContents> getTimelineBucket({
    required String key,
    String? view,
    String? kind,
    String? person,
    String? bbox,
  }) => _client.get<PhotosTimelineBucketContents>(
    '/api/photos/v1/timeline/buckets/${key}',
    query: {
      'view': view?.toString(),
      'kind': kind?.toString(),
      'person': person?.toString(),
      'bbox': bbox?.toString(),
    },
    decode: (json) =>
        PhotosTimelineBucketContents.fromJson(json as Map<String, dynamic>),
  );

  /// listAlbumAssets
  Future<PhotosAlbumAssetPage> listAlbumAssets({
    required String id,
    String? cursor,
    int? limit,
    String? newSince,
  }) => _client.get<PhotosAlbumAssetPage>(
    '/api/photos/v1/albums/${id}/assets',
    query: {
      'cursor': cursor?.toString(),
      'limit': limit?.toString(),
      'new_since': newSince?.toString(),
    },
    decode: (json) =>
        PhotosAlbumAssetPage.fromJson(json as Map<String, dynamic>),
  );

  /// listAlbumAssets, all pages.
  Stream<PhotosTimelineBucketItem> listAlbumAssetsAll({
    required String id,
    String? cursor,
    int? limit,
    String? newSince,
  }) => _client.pages(
    '/api/photos/v1/albums/${id}/assets',
    query: {
      'cursor': cursor?.toString(),
      'limit': limit?.toString(),
      'new_since': newSince?.toString(),
    },
    item: (json) =>
        PhotosTimelineBucketItem.fromJson(json as Map<String, dynamic>),
  );

  /// listAlbums
  Future<PhotosAlbumPage> listAlbums({
    String? filter,
    String? cursor,
    int? limit,
  }) => _client.get<PhotosAlbumPage>(
    '/api/photos/v1/albums',
    query: {
      'filter': filter?.toString(),
      'cursor': cursor?.toString(),
      'limit': limit?.toString(),
    },
    decode: (json) => PhotosAlbumPage.fromJson(json as Map<String, dynamic>),
  );

  /// listAlbums, all pages.
  Stream<PhotosAlbumSummary> listAlbumsAll({
    String? filter,
    String? cursor,
    int? limit,
  }) => _client.pages(
    '/api/photos/v1/albums',
    query: {
      'filter': filter?.toString(),
      'cursor': cursor?.toString(),
      'limit': limit?.toString(),
    },
    item: (json) => PhotosAlbumSummary.fromJson(json as Map<String, dynamic>),
  );

  /// listAssetFaces
  Future<PhotosAssetFaces> listAssetFaces({
    required String id,
    bool? includeHidden,
  }) => _client.get<PhotosAssetFaces>(
    '/api/photos/v1/assets/${id}/faces',
    query: {'include_hidden': includeHidden?.toString()},
    decode: (json) => PhotosAssetFaces.fromJson(json as Map<String, dynamic>),
  );

  /// listLeftBehindAlbums
  Future<PhotosLeftBehindPage> listLeftBehindAlbums({
    String? cursor,
    int? limit,
  }) => _client.get<PhotosLeftBehindPage>(
    '/api/photos/v1/albums/left-behind',
    query: {'cursor': cursor?.toString(), 'limit': limit?.toString()},
    decode: (json) =>
        PhotosLeftBehindPage.fromJson(json as Map<String, dynamic>),
  );

  /// listLeftBehindAlbums, all pages.
  Stream<PhotosLeftBehindAlbum> listLeftBehindAlbumsAll({
    String? cursor,
    int? limit,
  }) => _client.pages(
    '/api/photos/v1/albums/left-behind',
    query: {'cursor': cursor?.toString(), 'limit': limit?.toString()},
    item: (json) =>
        PhotosLeftBehindAlbum.fromJson(json as Map<String, dynamic>),
  );

  /// listMapClusters
  Future<PhotosMapClusters> listMapClusters({
    required String bbox,
    required int zoom,
  }) => _client.get<PhotosMapClusters>(
    '/api/photos/v1/map/clusters',
    query: {'bbox': bbox.toString(), 'zoom': zoom.toString()},
    decode: (json) => PhotosMapClusters.fromJson(json as Map<String, dynamic>),
  );

  /// listPersonFaces
  Future<PhotosPersonFacePage> listPersonFaces({
    required String id,
    String? cursor,
    int? limit,
  }) => _client.get<PhotosPersonFacePage>(
    '/api/photos/v1/persons/${id}/faces',
    query: {'cursor': cursor?.toString(), 'limit': limit?.toString()},
    decode: (json) =>
        PhotosPersonFacePage.fromJson(json as Map<String, dynamic>),
  );

  /// listPersonFaces, all pages.
  Stream<PhotosPersonFace> listPersonFacesAll({
    required String id,
    String? cursor,
    int? limit,
  }) => _client.pages(
    '/api/photos/v1/persons/${id}/faces',
    query: {'cursor': cursor?.toString(), 'limit': limit?.toString()},
    item: (json) => PhotosPersonFace.fromJson(json as Map<String, dynamic>),
  );

  /// listPersons
  Future<PhotosPersonPage> listPersons({
    String? q,
    bool? includeHidden,
    String? cursor,
    int? limit,
  }) => _client.get<PhotosPersonPage>(
    '/api/photos/v1/persons',
    query: {
      'q': q?.toString(),
      'include_hidden': includeHidden?.toString(),
      'cursor': cursor?.toString(),
      'limit': limit?.toString(),
    },
    decode: (json) => PhotosPersonPage.fromJson(json as Map<String, dynamic>),
  );

  /// listPersons, all pages.
  Stream<PhotosPerson> listPersonsAll({
    String? q,
    bool? includeHidden,
    String? cursor,
    int? limit,
  }) => _client.pages(
    '/api/photos/v1/persons',
    query: {
      'q': q?.toString(),
      'include_hidden': includeHidden?.toString(),
      'cursor': cursor?.toString(),
      'limit': limit?.toString(),
    },
    item: (json) => PhotosPerson.fromJson(json as Map<String, dynamic>),
  );

  /// listPhoneBackups
  Future<PhotosPhoneBackups> listPhoneBackups() =>
      _client.get<PhotosPhoneBackups>(
        '/api/photos/v1/phone-backups',
        decode: (json) =>
            PhotosPhoneBackups.fromJson(json as Map<String, dynamic>),
      );

  /// listTimelineBuckets
  Future<PhotosTimelineBucketList> listTimelineBuckets({
    String? view,
    String? kind,
    String? person,
    String? bbox,
  }) => _client.get<PhotosTimelineBucketList>(
    '/api/photos/v1/timeline/buckets',
    query: {
      'view': view?.toString(),
      'kind': kind?.toString(),
      'person': person?.toString(),
      'bbox': bbox?.toString(),
    },
    decode: (json) =>
        PhotosTimelineBucketList.fromJson(json as Map<String, dynamic>),
  );

  /// lookupAssets
  Future<PhotosLookupResult> lookupAssets({
    required PhotosLookupRequest body,
  }) => _client.post<PhotosLookupResult>(
    '/api/photos/v1/assets/lookup',
    body: body.toJson(),
    decode: (json) => PhotosLookupResult.fromJson(json as Map<String, dynamic>),
  );

  /// markAlbumSeen
  Future<void> markAlbumSeen({
    required String id,
    required PhotosAlbumSeen body,
  }) => _client.post<void>(
    '/api/photos/v1/albums/${id}/seen',
    body: body.toJson(),
  );

  /// mergePersons
  Future<PhotosPerson> mergePersons({
    required String id,
    String? ifMatch,
    required PhotosMergePersons body,
  }) => _client.post<PhotosPerson>(
    '/api/photos/v1/persons/${id}/merge',
    body: body.toJson(),
    ifMatch: ifMatch,
    decode: (json) => PhotosPerson.fromJson(json as Map<String, dynamic>),
  );

  /// openDownload
  Future<Stream<List<int>>> openDownload({required String token}) =>
      _client.getStream('/api/photos/v1/downloads/${token}');

  /// removeAlbumAssets
  Future<PhotosRemovedAssets> removeAlbumAssets({
    required String id,
    required PhotosRemoveAssets body,
  }) => _client.post<PhotosRemovedAssets>(
    '/api/photos/v1/albums/${id}/assets/remove',
    body: body.toJson(),
    decode: (json) =>
        PhotosRemovedAssets.fromJson(json as Map<String, dynamic>),
  );

  /// reportPhoneBackup
  Future<void> reportPhoneBackup({required PhotosReportPhoneBackup body}) =>
      _client.post<void>('/api/photos/v1/phone-backups', body: body.toJson());

  /// setAssetsState
  Future<PhotosSetStateResult> setAssetsState({
    required PhotosSetStateRequest body,
  }) => _client.post<PhotosSetStateResult>(
    '/api/photos/v1/assets/state',
    body: body.toJson(),
    decode: (json) =>
        PhotosSetStateResult.fromJson(json as Map<String, dynamic>),
  );

  /// splitPerson
  Future<PhotosPerson> splitPerson({
    required String id,
    String? ifMatch,
    required PhotosSplitPerson body,
  }) => _client.post<PhotosPerson>(
    '/api/photos/v1/persons/${id}/split',
    body: body.toJson(),
    ifMatch: ifMatch,
    decode: (json) => PhotosPerson.fromJson(json as Map<String, dynamic>),
  );

  /// suggestAlbum
  Future<PhotosAlbumPending> suggestAlbum({required PhotosSuggestAlbum body}) =>
      _client.put<PhotosAlbumPending>(
        '/api/photos/v1/album-handoff',
        body: body.toJson(),
        decode: (json) =>
            PhotosAlbumPending.fromJson(json as Map<String, dynamic>),
      );

  /// takeOffPerson
  Future<PhotosTakenOffPerson> takeOffPerson({
    required String id,
    required PhotosTakeOffPerson body,
  }) => _client.post<PhotosTakenOffPerson>(
    '/api/photos/v1/persons/${id}/assets/remove',
    body: body.toJson(),
    decode: (json) =>
        PhotosTakenOffPerson.fromJson(json as Map<String, dynamic>),
  );

  /// updateAlbum
  Future<PhotosAlbum> updateAlbum({
    required String id,
    String? ifMatch,
    required PhotosUpdateAlbum body,
  }) => _client.patch<PhotosAlbum>(
    '/api/photos/v1/albums/${id}',
    body: body.toJson(),
    ifMatch: ifMatch,
    decode: (json) => PhotosAlbum.fromJson(json as Map<String, dynamic>),
  );

  /// updatePerson
  Future<PhotosPerson> updatePerson({
    required String id,
    String? ifMatch,
    required PhotosUpdatePerson body,
  }) => _client.patch<PhotosPerson>(
    '/api/photos/v1/persons/${id}',
    body: body.toJson(),
    ifMatch: ifMatch,
    decode: (json) => PhotosPerson.fromJson(json as Map<String, dynamic>),
  );
}
