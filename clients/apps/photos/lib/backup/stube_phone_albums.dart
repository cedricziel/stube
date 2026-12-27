import 'dart:math';

import 'package:http/http.dart' as http;
import 'package:stube_core/stube_core.dart'
    show AccountSession, AlbumAssetSkip, PhotosAlbumsClient, StubeProblem;

import '../import/album_guard.dart' show AlbumListing;
import '../import/albums_adapter.dart';
import '../import/landing_files_adapter.dart' show LandingGuard;
import '../import/library_adapters.dart';
import 'phone_albums.dart';

/// [PhoneAlbumRemote] over the Photos album and lookup routes of one account session.
final class StubePhoneAlbumRemote implements PhoneAlbumRemote {
  StubePhoneAlbumRemote._(this._list, this._albums, this._lookup);

  /// The calls of [session], sent only while [isCurrent] says so.
  factory StubePhoneAlbumRemote.forSession(
    AccountSession session, {
    required http.Client httpClient,
    required bool Function() isCurrent,
    required Future<void> Function(AccountSession session)
    onAuthenticationFailure,
    Future<void>? cancel,
    Duration timeout = const Duration(seconds: 60),
  }) => StubePhoneAlbumRemote._(
    SdkAlbums.forSession(
      session,
      httpClient: httpClient,
      isCurrent: isCurrent,
      onAuthenticationFailure: onAuthenticationFailure,
      cancel: cancel,
      timeout: timeout,
    ),
    PhotosAlbumsClient.forSession(
      session,
      httpClient: LandingGuard(
        isCurrent: isCurrent,
        cancel: cancel,
        timeout: timeout,
      ).wrap(httpClient),
      isCurrent: isCurrent,
      onAuthenticationFailure: onAuthenticationFailure,
    ),
    HttpLibraryLookup.forSession(
      session,
      httpClient: httpClient,
      isCurrent: isCurrent,
      onAuthenticationFailure: onAuthenticationFailure,
      cancel: cancel,
      timeout: timeout,
    ),
  );

  final SdkAlbums _list;
  final PhotosAlbumsClient _albums;
  final HttpLibraryLookup _lookup;

  @override
  Future<Set<String>> ownedIds() async => {
    for (final album in await _owned()) album.id,
  };

  @override
  Future<Set<String>> ownedTitles() async => {
    for (final album in await _owned()) ?album.name,
  };

  // A phone album is only ever mapped to one of the person's own.
  Future<Iterable<AlbumListing>> _owned() async =>
      (await _list.list()).where((album) => album.role == 'owner');

  @override
  Future<String> create(String title, {required String key}) =>
      _albums.createAlbum(title, idempotencyKey: key);

  @override
  Future<Map<String, String>> lookup(List<String> blake3) =>
      _lookup.lookup(blake3);

  @override
  Future<Set<String>?> add(String albumId, List<String> assetIds) async {
    try {
      final done = await _albums.addAssets(
        albumId,
        assetIds,
        idempotencyKey: _newKey(),
      );
      return {
        ...done.added,
        for (final MapEntry(:key, :value) in done.skipped.entries)
          if (value == AlbumAssetSkip.alreadyPresent) key,
      };
    } on StubeProblem catch (problem) {
      if (problem.status == 404) return null;
      rethrow;
    }
  }

  static String _newKey() {
    final random = Random.secure();
    return List.generate(
      16,
      (_) => random.nextInt(256).toRadixString(16).padLeft(2, '0'),
    ).join();
  }
}
