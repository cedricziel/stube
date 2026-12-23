import 'library_source.dart';

/// The date that decides whether [asset] is inside a backup's range: when it was taken, or when
/// it was last modified if the platform does not say. An edit of an old photo does not move it
/// into the range. It is the date the onboarding count uses.
DateTime libraryDateOf(LibraryAsset asset) => asset.takenAt ?? asset.modifiedAt;

/// Whether a date, as milliseconds since the epoch, is inside the range that starts at [since]:
/// the start itself counts, and no start is all time.
bool isOnOrAfter(DateTime? since, int milliseconds) =>
    since == null || milliseconds >= since.millisecondsSinceEpoch;

/// The library from a start day on: an asset dated before [since] ([libraryDateOf]) is not
/// scanned, recorded, hashed, staged or sent, because the run never sees it. Every asset is
/// judged on its own and the stream is read to its end: the library's order is the platform's
/// nearest date, not this one, so an older asset says nothing about the ones after it.
final class SinceLibrarySource implements LibraryListingSource {
  /// [source] limited to what is dated on or after [since]; `null` is all of it.
  SinceLibrarySource(this._source, this.since);

  final LibrarySource _source;

  /// The first day that counts, or `null` for all time.
  final DateTime? since;

  @override
  Future<LibraryAccess> access() => _source.access();

  @override
  Stream<List<int>> open(String localId, String resource) =>
      _source.open(localId, resource);

  @override
  Stream<LibraryListing> listing() async* {
    await for (final listed in _source.listing()) {
      if (isOnOrAfter(since, listed.date.millisecondsSinceEpoch)) yield listed;
    }
  }

  @override
  Future<LibraryAsset?> named(String localId) => _source.namedById(localId);

  @override
  Stream<LibraryAsset> assets() async* {
    await for (final asset in _source.assets()) {
      if (isOnOrAfter(since, libraryDateOf(asset).millisecondsSinceEpoch)) {
        yield asset;
      }
    }
  }
}
