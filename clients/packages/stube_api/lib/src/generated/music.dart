// GENERATED CODE - DO NOT MODIFY BY HAND.
// Generated from server/openapi.json by stube_api_gen.

// ignore_for_file: type=lint

import 'dart:async';

import '../runtime/stube_client.dart';
import 'models.dart';

class MusicApi {
  const MusicApi(this._client);

  final StubeClient _client;

  /// getArtist
  Future<ArtistDetail> getArtist({required String id}) =>
      _client.get<ArtistDetail>(
        '/api/music/v1/artists/${id}',
        decode: (json) => ArtistDetail.fromJson(json as Map<String, dynamic>),
      );

  /// getLibraryStatus
  Future<LibraryStatus> getLibraryStatus() => _client.get<LibraryStatus>(
    '/api/music/v1/library',
    decode: (json) => LibraryStatus.fromJson(json as Map<String, dynamic>),
  );

  /// getMusicAlbum
  Future<AlbumDetail> getMusicAlbum({required String id}) =>
      _client.get<AlbumDetail>(
        '/api/music/v1/albums/${id}',
        decode: (json) => AlbumDetail.fromJson(json as Map<String, dynamic>),
      );

  /// getMusicArtwork
  Future<Stream<List<int>>> getMusicArtwork({required String id, int? size}) =>
      _client.getStream(
        '/api/music/v1/artwork/${id}',
        query: {'size': size?.toString()},
      );

  /// getTrack
  Future<TrackDetail> getTrack({required String id}) =>
      _client.get<TrackDetail>(
        '/api/music/v1/tracks/${id}',
        decode: (json) => TrackDetail.fromJson(json as Map<String, dynamic>),
      );

  /// getTrackLyrics
  Future<LyricsResponse> getTrackLyrics({required String id}) =>
      _client.get<LyricsResponse>(
        '/api/music/v1/tracks/${id}/lyrics',
        decode: (json) => LyricsResponse.fromJson(json as Map<String, dynamic>),
      );

  /// listArtists
  Future<ArtistPage> listArtists({String? cursor, int? limit}) =>
      _client.get<ArtistPage>(
        '/api/music/v1/artists',
        query: {'cursor': cursor?.toString(), 'limit': limit?.toString()},
        decode: (json) => ArtistPage.fromJson(json as Map<String, dynamic>),
      );

  /// listArtists, all pages.
  Stream<ArtistSummary> listArtistsAll({String? cursor, int? limit}) =>
      _client.pages(
        '/api/music/v1/artists',
        query: {'cursor': cursor?.toString(), 'limit': limit?.toString()},
        item: (json) => ArtistSummary.fromJson(json as Map<String, dynamic>),
      );

  /// listGenres
  Future<GenrePage> listGenres({String? cursor, int? limit}) =>
      _client.get<GenrePage>(
        '/api/music/v1/genres',
        query: {'cursor': cursor?.toString(), 'limit': limit?.toString()},
        decode: (json) => GenrePage.fromJson(json as Map<String, dynamic>),
      );

  /// listGenres, all pages.
  Stream<GenreSummary> listGenresAll({String? cursor, int? limit}) =>
      _client.pages(
        '/api/music/v1/genres',
        query: {'cursor': cursor?.toString(), 'limit': limit?.toString()},
        item: (json) => GenreSummary.fromJson(json as Map<String, dynamic>),
      );

  /// listMusicAlbums
  Future<AlbumPage> listMusicAlbums({
    String? cursor,
    int? limit,
    String? sort,
  }) => _client.get<AlbumPage>(
    '/api/music/v1/albums',
    query: {
      'cursor': cursor?.toString(),
      'limit': limit?.toString(),
      'sort': sort?.toString(),
    },
    decode: (json) => AlbumPage.fromJson(json as Map<String, dynamic>),
  );

  /// listMusicAlbums, all pages.
  Stream<AlbumSummary> listMusicAlbumsAll({
    String? cursor,
    int? limit,
    String? sort,
  }) => _client.pages(
    '/api/music/v1/albums',
    query: {
      'cursor': cursor?.toString(),
      'limit': limit?.toString(),
      'sort': sort?.toString(),
    },
    item: (json) => AlbumSummary.fromJson(json as Map<String, dynamic>),
  );

  /// listTracks
  Future<TrackPage> listTracks({
    String? cursor,
    int? limit,
    String? q,
    String? file,
    String? sort,
  }) => _client.get<TrackPage>(
    '/api/music/v1/tracks',
    query: {
      'cursor': cursor?.toString(),
      'limit': limit?.toString(),
      'q': q?.toString(),
      'file': file?.toString(),
      'sort': sort?.toString(),
    },
    decode: (json) => TrackPage.fromJson(json as Map<String, dynamic>),
  );

  /// listTracks, all pages.
  Stream<TrackSummary> listTracksAll({
    String? cursor,
    int? limit,
    String? q,
    String? file,
    String? sort,
  }) => _client.pages(
    '/api/music/v1/tracks',
    query: {
      'cursor': cursor?.toString(),
      'limit': limit?.toString(),
      'q': q?.toString(),
      'file': file?.toString(),
      'sort': sort?.toString(),
    },
    item: (json) => TrackSummary.fromJson(json as Map<String, dynamic>),
  );

  /// rescanLibrary
  Future<RescanJob> rescanLibrary() => _client.post<RescanJob>(
    '/api/music/v1/library/rescan',
    decode: (json) => RescanJob.fromJson(json as Map<String, dynamic>),
  );

  /// streamTrack
  Future<Stream<List<int>>> streamTrack({required String id, bool? download}) =>
      _client.getStream(
        '/api/music/v1/tracks/${id}/stream',
        query: {'download': download?.toString()},
      );
}
