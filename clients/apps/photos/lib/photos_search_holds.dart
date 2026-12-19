import 'package:stube_photos/stube_photos.dart';

/// What a held request is: a first page of [query], a continuation of it from one sealed cursor,
/// or the probe that follows an empty first page. Two requests are the same only when all three
/// parts are the same.
typedef PhotosSearchHoldKey = ({String kind, String query, String? cursor});

/// The waits servers asked for, one per exact request.
///
/// A `Retry-After` holds the request that received it and nothing else: another query, another
/// cursor and the probe each have their own wait or none. A wait that ended is forgotten as soon
/// as anyone reads or writes, and the table never holds more than [maxEntries] waits, so it
/// cannot grow for as long as the screen lives.
final class PhotosSearchHolds {
  /// Creates an empty table of at most [maxEntries] waits.
  PhotosSearchHolds({this.maxEntries = 64});

  /// The most waits kept at once; the one ending soonest goes first.
  final int maxEntries;

  final _until = <PhotosSearchHoldKey, DateTime>{};

  /// The first page of [query].
  static PhotosSearchHoldKey first(String query) =>
      (kind: 'search', query: query, cursor: null);

  /// The continuation of [query] from the sealed [cursor].
  static PhotosSearchHoldKey page(String query, String cursor) =>
      (kind: 'search', query: query, cursor: cursor);

  /// The probe that tells an empty first page of [query] from a household without Photos.
  static PhotosSearchHoldKey probe(String query) =>
      (kind: 'probe', query: query, cursor: null);

  /// How many waits are kept.
  int get length => _until.length;

  /// Whether [key] still has to wait at [now].
  bool isHeld(PhotosSearchHoldKey key, DateTime now) {
    _prune(now);
    return _until.containsKey(key);
  }

  /// How much longer [key] has to wait at [now]; null when it does not.
  Duration? remaining(PhotosSearchHoldKey key, DateTime now) {
    _prune(now);
    final until = _until[key];
    return until?.difference(now);
  }

  /// Holds [key] for [asked], clamped to `[0, photosSearchRetryAfterCap]`; no wait, a zero one or
  /// an unusable one holds nothing. A longer wait already there for the same key is kept.
  void hold(PhotosSearchHoldKey key, Duration? asked, DateTime now) {
    _prune(now);
    final wait = clampRetryAfter(asked);
    if (wait == null || wait <= Duration.zero) return;
    final until = now.add(wait);
    final earlier = _until[key];
    if (earlier == null || until.isAfter(earlier)) _until[key] = until;
    while (_until.length > maxEntries) {
      final soonest = _until.entries.reduce(
        (a, b) => a.value.isBefore(b.value) ? a : b,
      );
      _until.remove(soonest.key);
    }
  }

  /// Forgets every wait: the session or the account these belonged to is gone.
  void clear() => _until.clear();

  void _prune(DateTime now) =>
      _until.removeWhere((_, until) => !now.isBefore(until));
}
