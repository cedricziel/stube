import 'dart:async';

import 'package:flutter/foundation.dart' show ValueListenable;
import 'package:flutter/widgets.dart';
import 'package:http/http.dart' as http;
import 'package:stube_core/stube_core.dart';

import 'photos_new_mark.dart';

/// The album with something new that changed last.
final class NewestNewAlbum {
  /// Creates the summary.
  const NewestNewAlbum({
    required this.id,
    required this.title,
    required this.count,
    required this.neverOpened,
    required this.changedAt,
  });

  /// The album's global id.
  final String id;

  /// Its title.
  final String title;

  /// How many of its pictures are new.
  final int count;

  /// Whether the account has never opened it, so all of it is new.
  final bool neverOpened;

  /// When it last changed.
  final DateTime changedAt;
}

/// How many albums have something new, for the Albums tab and its switches.
///
/// It reads every page of both album lists when started, when asked and when
/// the app comes back. Its [value] is the two together. Nobody asked for these
/// reads, so a failure says nothing, ends no session and keeps the last counts.
class PhotosNewAlbums extends ChangeNotifier
    with WidgetsBindingObserver
    implements ValueListenable<int> {
  /// Counts the albums of [session]'s account while [isCurrent].
  PhotosNewAlbums({
    required this.session,
    required this.httpClient,
    required this.isCurrent,
  });

  /// The account and server whose albums are counted.
  final AccountSession session;

  /// Shared HTTP transport.
  final http.Client httpClient;

  /// Whether [session] is still the one on screen.
  final bool Function() isCurrent;

  /// The new albums, keyed by whether the list is the shared one.
  final _new = {false: <String>{}, true: <String>{}};

  /// Albums marked seen, with the number of the last read begun by then.
  final _seen = <String, int>{};
  int _reads = 0;
  bool _reading = false;
  bool _again = false;
  bool _disposed = false;

  bool get _live => !_disposed && isCurrent();

  /// The album with something new that changed last, from the latest read.
  NewestNewAlbum? get newest => _newest;
  NewestNewAlbum? _newest;

  /// How many of the account's own albums, or of those shared with it.
  int count({required bool shared}) => _new[shared]!.length;

  @override
  int get value => count(shared: false) + count(shared: true);

  /// Reads the counts now and whenever the app comes back.
  void start() {
    WidgetsBinding.instance.addObserver(this);
    unawaited(refresh());
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == AppLifecycleState.resumed) unawaited(refresh());
  }

  /// Reads both lists again, once more when a read is already under way.
  Future<void> refresh() async {
    if (_reading) {
      _again = true;
      return;
    }
    _reading = true;
    do {
      _again = false;
      await _read();
    } while (_again && _live);
    _reading = false;
  }

  Future<void> _read() async {
    if (!_live) return;
    final read = ++_reads;
    final client = OwnerAlbumListClient(
      session: session,
      httpClient: httpClient,
      isCurrent: () => _live,
      onAuthenticationFailure: (_) async {},
    );
    final found = <bool, Set<String>>{};
    NewestNewAlbum? newest;
    try {
      for (final shared in [false, true]) {
        final ids = found[shared] = <String>{};
        final cursors = <String>{};
        String? cursor;
        do {
          final page = await client.listAlbums(
            cursor: cursor,
            limit: 100,
            shared: shared,
          );
          for (final album in page.items) {
            if (albumNewMark(album) == null) continue;
            ids.add(album.id);
            final neverOpened = album.neverOpened ?? false;
            final count = neverOpened ? album.count : album.newCount ?? 0;
            if (count > 0 &&
                (newest == null || album.updatedAt.isAfter(newest.changedAt))) {
              newest = NewestNewAlbum(
                id: album.id,
                title: album.title,
                count: count,
                neverOpened: neverOpened,
                changedAt: album.updatedAt.toLocal(),
              );
            }
          }
          cursor = page.nextCursor;
          // A server that repeats a cursor would never end.
        } while (cursor != null && cursors.add(cursor));
      }
    } on Object {
      return;
    }
    if (!_live) return;
    for (final shared in [false, true]) {
      _new[shared]!
        ..clear()
        // A read begun before an album was seen still says new.
        ..addAll(found[shared]!.where((id) => (_seen[id] ?? 0) < read));
    }
    _newest = newest != null && (_seen[newest.id] ?? 0) < read ? newest : null;
    notifyListeners();
  }

  /// The album [id] was just seen, so it has nothing new.
  void saw(String id) {
    if (_disposed) return;
    _seen[id] = _reads;
    if (_newest?.id == id) _newest = null;
    for (final ids in _new.values) {
      ids.remove(id);
    }
    notifyListeners();
  }

  @override
  void dispose() {
    _disposed = true;
    WidgetsBinding.instance.removeObserver(this);
    super.dispose();
  }
}
