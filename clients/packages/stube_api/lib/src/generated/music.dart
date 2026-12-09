// GENERATED CODE - DO NOT MODIFY BY HAND.
// Generated from server/openapi.json by stube_api_gen.

// ignore_for_file: type=lint

import '../runtime/stube_client.dart';
import 'models.dart';

class MusicApi {
  const MusicApi(this._client);

  final StubeClient _client;

  /// getAlbum
  Future<AlbumDetail> getAlbum({required String id}) =>
      _client.get<AlbumDetail>(
        '/api/music/v1/albums/${id}',
        decode: (json) => AlbumDetail.fromJson(json as Map<String, dynamic>),
      );

  /// listAlbums
  Future<AlbumPage> listAlbums({String? cursor, int? limit}) =>
      _client.get<AlbumPage>(
        '/api/music/v1/albums',
        query: {'cursor': cursor?.toString(), 'limit': limit?.toString()},
        decode: (json) => AlbumPage.fromJson(json as Map<String, dynamic>),
      );

  /// listAlbums, all pages.
  Stream<AlbumSummary> listAlbumsAll({String? cursor, int? limit}) =>
      _client.pages(
        '/api/music/v1/albums',
        query: {'cursor': cursor?.toString(), 'limit': limit?.toString()},
        item: (json) => AlbumSummary.fromJson(json as Map<String, dynamic>),
      );
}
