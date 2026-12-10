// GENERATED CODE - DO NOT MODIFY BY HAND.
// Generated from server/openapi.json by stube_api_gen.

// ignore_for_file: type=lint

import '../runtime/stube_client.dart';
import 'models.dart';

class PhotosApi {
  const PhotosApi(this._client);

  final StubeClient _client;

  /// getTimelineBucket
  Future<PhotosTimelineBucketContents> getTimelineBucket({
    required String key,
    String? view,
    String? kind,
  }) => _client.get<PhotosTimelineBucketContents>(
    '/api/photos/v1/timeline/buckets/${key}',
    query: {'view': view?.toString(), 'kind': kind?.toString()},
    decode: (json) =>
        PhotosTimelineBucketContents.fromJson(json as Map<String, dynamic>),
  );

  /// listTimelineBuckets
  Future<PhotosTimelineBucketList> listTimelineBuckets({
    String? view,
    String? kind,
  }) => _client.get<PhotosTimelineBucketList>(
    '/api/photos/v1/timeline/buckets',
    query: {'view': view?.toString(), 'kind': kind?.toString()},
    decode: (json) =>
        PhotosTimelineBucketList.fromJson(json as Map<String, dynamic>),
  );
}
