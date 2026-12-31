import 'dart:async';

import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'album_contributions.dart';
import 'owner_album_contents_view.dart';
import 'photos_search_albums_controller.dart';
import 'photos_send_copy.dart';
import 'texts/search_words.dart';

/// What the search screen needs of its app to show albums: the person's album lists and the
/// household's names, which give a hit its count, cover and sharer, and the page an album opens on.
///
/// It is the same set the Albums destination takes, so a host passes what it already holds. The
/// album search itself is the screen's own client; without a host the screen shows photos only.
class PhotosSearchAlbumsHost {
  /// Creates the host for [session].
  const PhotosSearchAlbumsHost({
    required this.session,
    required this.httpClient,
    required this.isSessionActive,
    required this.onAuthenticationFailure,
    required this.retryDeadline,
    required this.onRetryAfter,
    this.onSignInAgain,
    this.copies,
    this.filledByBackup,
    this.contributions = const CoreAlbumContributions(),
    this.now,
  });

  /// The most pages of one album list read for a search: a bound on a very large household.
  static const maxListPages = 20;

  /// The account whose albums are read.
  final AccountSession session;

  /// The app's shared HTTP transport.
  final http.Client httpClient;

  /// Whether this session is still the active one of its app.
  final bool Function(AccountSession session) isSessionActive;

  /// Ends the account when an opened album finds it signed out. The lists never call it: nobody
  /// asked for them, so a failure there only leaves the albums out of the search.
  final Future<void> Function(AccountSession session) onAuthenticationFailure;

  /// See [OwnerAlbumContentsView.onSignInAgain].
  final Future<void> Function(AccountSession session)? onSignInAgain;

  /// The app's retry deadline for this account's album requests.
  final DateTime? Function(AccountSession session) retryDeadline;

  /// Remembers a `Retry-After` the album requests received.
  final void Function(AccountSession session, DateTime deadline) onRetryAfter;

  /// Saves an opened photo to the device, when the app can.
  final PhotosSendCopyService? copies;

  /// Whether this device's backup fills an album; null where there is none.
  final Future<bool> Function(String album)? filledByBackup;

  /// Who may add to a shared album and who added what.
  final AlbumContributions contributions;

  /// The clock retry countdowns use; wall time when null.
  final DateTime Function()? now;

  bool _current() => isSessionActive(session);

  /// The person's own albums and the ones shared with them, every page.
  Future<List<PhotosAlbumSummary>> listAlbums() async {
    final client = OwnerAlbumListClient(
      session: session,
      httpClient: httpClient,
      isCurrent: _current,
      onAuthenticationFailure: (_) async {},
    );
    Future<List<PhotosAlbumSummary>> all({required bool shared}) async {
      final albums = <PhotosAlbumSummary>[];
      String? cursor;
      for (var page = 0; page < maxListPages; page++) {
        final read = await client.listAlbums(
          cursor: cursor,
          limit: 100,
          shared: shared,
        );
        albums.addAll(read.items);
        cursor = read.nextCursor;
        if (cursor == null) break;
      }
      return albums;
    }

    final lists = await Future.wait([all(shared: false), all(shared: true)]);
    return [...lists[0], ...lists[1]];
  }

  /// The household's display names by account id.
  Future<Map<String, String>> memberNames() async {
    final members = await HouseholdMembersClient(
      session: session,
      httpClient: httpClient,
      isCurrent: _current,
      onAuthenticationFailure: (_) async {},
    ).listMembers();
    return {for (final member in members) member.id: member.displayName};
  }

  /// A page that shows [album]; popping it returns whether the album's membership changed (the
  /// person left it, or its sharing did), so the search can read the lists again.
  Route<bool> albumRoute(PhotosSearchAlbum album) => MaterialPageRoute<bool>(
    settings: const RouteSettings(name: 'photos.search.album'),
    builder: (_) => StubeTranslated(
      child: _SearchAlbumPage(host: this, album: album),
    ),
  );
}

class _SearchAlbumPage extends StatefulWidget {
  const _SearchAlbumPage({required this.host, required this.album});

  final PhotosSearchAlbumsHost host;
  final PhotosSearchAlbum album;

  @override
  State<_SearchAlbumPage> createState() => _SearchAlbumPageState();
}

class _SearchAlbumPageState extends State<_SearchAlbumPage> {
  final _inner = AlbumInnerBack();
  var _changed = false;

  void _leave() => Navigator.of(context).pop(_changed);

  @override
  Widget build(BuildContext context) {
    final host = widget.host;
    return Scaffold(
      body: SafeArea(
        bottom: false,
        child: PopScope<bool>(
          canPop: false,
          onPopInvokedWithResult: (didPop, _) {
            // What is open inside the album takes the Back first.
            if (!didPop && !_inner.close()) _leave();
          },
          child: OwnerAlbumContentsView(
            album: widget.album.summary,
            session: host.session,
            httpClient: host.httpClient,
            isSessionActive: host.isSessionActive,
            onAuthenticationFailure: host.onAuthenticationFailure,
            onSignInAgain: host.onSignInAgain,
            retryDeadline: host.retryDeadline,
            onRetryAfter: host.onRetryAfter,
            now: host.now,
            ownerName: widget.album.sharedBy,
            copies: host.copies,
            filledByBackup: host.filledByBackup,
            contributions: host.contributions,
            fillsPage: true,
            backLabel: SearchWords.of(context).backToResults,
            innerBack: _inner,
            onMembershipChanged: () => _changed = true,
            onLeft: () {
              _changed = true;
              _leave();
            },
            onBack: _leave,
          ),
        ),
      ),
    );
  }
}
