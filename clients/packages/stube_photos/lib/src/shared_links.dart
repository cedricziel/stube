import 'dart:async';

import 'package:flutter/services.dart' show LogicalKeyboardKey;
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'album_page.dart';
import 'photo_capture_time.dart';
import 'photos_album_cover.dart';
import 'photos_album_cover_slot.dart';
import 'photos_library_thumbnail_loader.dart';
import 'photos_link_problem.dart';
import 'texts/album_words.dart';
import 'texts/viewer_words.dart';

/// The links the account made to single photos, each with its picture and "End link".
class SharedLinks extends StatefulWidget {
  /// Creates the page.
  const SharedLinks({
    required this.session,
    required this.httpClient,
    required this.isSessionActive,
    required this.onAuthenticationFailure,
    required this.onRetryAfter,
    required this.thumbnails,
    required this.onChanged,
    required this.onBack,
    this.enabled = true,
    this.fillsPage = false,
    this.now,
    super.key,
  });

  /// The account whose links these are.
  final AccountSession session;

  /// Shared HTTP transport.
  final http.Client httpClient;

  /// Confirms requests still belong to this session.
  final bool Function(AccountSession session) isSessionActive;

  /// Ends the expired account through its account-scoped sign-out path.
  final Future<void> Function(AccountSession session) onAuthenticationFailure;

  /// Called with the time the server asks to wait.
  final ValueChanged<Duration> onRetryAfter;

  /// Where the pictures come from.
  final PhotosLibraryThumbnailLoader thumbnails;

  /// Called with the links each time they were read or one was ended.
  final ValueChanged<List<PhotoLink>> onChanged;

  /// Returns to the album list.
  final VoidCallback onBack;

  /// Whether requests may be sent now.
  final bool enabled;

  /// Whether the view has the height of a page to itself; see [AlbumPage.fills].
  final bool fillsPage;

  /// Where the time is read; a test passes a fake.
  final DateTime Function()? now;

  @override
  State<SharedLinks> createState() => _SharedLinksState();
}

class _SharedLinksState extends State<SharedLinks> {
  final _back = FocusNode();
  List<PhotoLink>? _links;
  Object? _failure;

  /// The photos that could be read, by id. One that could not has no picture and no date.
  final _photos = <String, PhotosTimelineBucketItem>{};
  String? _ending;
  String? _notice;

  @override
  void initState() {
    super.initState();
    unawaited(_load());
  }

  @override
  void dispose() {
    _back.dispose();
    super.dispose();
  }

  bool _current() => mounted && widget.isSessionActive(widget.session);

  SharingClient get _sharing => SharingClient.forSession(
    widget.session,
    httpClient: widget.httpClient,
    isCurrent: _current,
    onAuthenticationFailure: widget.onAuthenticationFailure,
  );

  void _waitIfAsked(Object error) {
    if (error is! StubeProblem) return;
    if (error.retryAfter case final delay? when delay > Duration.zero) {
      widget.onRetryAfter(delay);
    }
  }

  Future<void> _load() async {
    setState(() => _failure = null);
    try {
      final links = await _sharing.myPhotoLinks();
      if (!_current()) return;
      setState(() => _links = links);
      widget.onChanged(links);
      await _readPhotos(links);
    } on Object catch (error) {
      if (!_current()) return;
      _waitIfAsked(error);
      setState(() => _failure = error);
    }
  }

  /// One photo at a time, so a long list does not run into the server's rate limit.
  Future<void> _readPhotos(List<PhotoLink> links) async {
    final client = OwnerAlbumContentsClient(
      session: widget.session,
      httpClient: widget.httpClient,
      isCurrent: _current,
      // Nobody asked for a picture, so it never ends the session.
      onAuthenticationFailure: (_) async {},
    );
    for (final link in links) {
      if (_photos.containsKey(link.asset)) continue;
      try {
        final photo = await client.linkedPhoto(link.asset);
        if (!_current()) return;
        setState(() => _photos[link.asset] = photo);
      } on Object {
        if (!_current()) return;
      }
    }
  }

  Future<void> _end(PhotoLink link) async {
    if (_ending != null || !widget.enabled) return;
    final says = ViewerWords.of(context);
    setState(() {
      _ending = link.id;
      _notice = null;
    });
    try {
      await _sharing.endLink(link.id);
      if (!_current()) return;
      final links = [
        for (final other in _links!)
          if (other.id != link.id) other,
      ];
      setState(() {
        _links = links;
        _notice = says.linkEnded;
      });
      widget.onChanged(links);
      // The button that had focus is gone with its row.
      _back.requestFocus();
    } on Object catch (error) {
      if (!_current()) return;
      _waitIfAsked(error);
      setState(() => _notice = says.linkNotEnded);
    } finally {
      if (mounted) setState(() => _ending = null);
    }
  }

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final says = ViewerWords.of(context);
    final inset = AlbumPage.inset(context);
    return CallbackShortcuts(
      bindings: {
        const SingleActivator(LogicalKeyboardKey.escape): widget.onBack,
      },
      child: AlbumPage(
        fills: widget.fillsPage,
        bar: StubePageBar(
          primary: widget.fillsPage,
          title: says.sharedLinks,
          backLabel: AlbumWords.of(context).backToAlbums,
          backFocus: _back,
          autofocusBack: true,
          onBack: widget.onBack,
        ),
        children: [
          AlbumPage.rows(
            context,
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              spacing: tokens.space4,
              children: [
                // Keeps the first row clear of the bar.
                const SizedBox.shrink(),
                if (_notice case final notice?)
                  Padding(
                    padding: inset,
                    child: Semantics(liveRegion: true, child: Text(notice)),
                  ),
                ..._content(context, tokens, says),
              ],
            ),
          ),
        ],
      ),
    );
  }

  List<Widget> _content(
    BuildContext context,
    StubeTokens tokens,
    ViewerWords says,
  ) {
    final inset = AlbumPage.inset(context);
    final failure = _failure;
    if (failure is StubeProblem) {
      return [
        ViewerProblemView(
          problem: failure,
          onRetry: _load,
          now: widget.now ?? DateTime.now,
        ),
      ];
    }
    if (failure != null) {
      return [
        Padding(
          padding: inset,
          child: Semantics(liveRegion: true, child: Text(says.linksOffline)),
        ),
        Padding(
          padding: inset,
          child: OutlinedButton(onPressed: _load, child: Text(says.tryAgain)),
        ),
      ];
    }
    final links = _links;
    if (links == null) return [StubeLoading(label: says.sharedLinks)];
    if (links.isEmpty) {
      return [StubeEmptyState(icon: 'photos', title: says.noSharedLinks)];
    }
    return [for (final link in links) _row(context, link, tokens, says)];
  }

  Widget _row(
    BuildContext context,
    PhotoLink link,
    StubeTokens tokens,
    ViewerWords says,
  ) {
    final words = MaterialLocalizations.of(context);
    final photo = _photos[link.asset];
    final clock = photo == null ? null : photoCaptureTime(photo.takenLocal);
    final taken = clock == null ? null : DateTime.tryParse(clock);
    final date = taken == null ? null : words.formatFullDate(taken);
    Widget picture(ImageProvider? image) => Semantics(
      image: true,
      label: date ?? says.photo,
      child: PhotosAlbumCover(image: image),
    );
    return Padding(
      key: ValueKey(link.id),
      padding: AlbumPage.inset(context),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        spacing: tokens.space3,
        children: [
          switch (photo) {
            null => picture(null),
            final item => PhotosAlbumCoverSlot(
              loader: widget.thumbnails,
              item: item,
              waiting: !widget.enabled,
              builder: (_, image) => picture(image),
            ),
          },
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  says.linkExpires(
                    words.formatShortDate(
                      DateTime.parse(link.expiresAt).toLocal(),
                    ),
                    password: link.hasPassword,
                  ),
                ),
                TextButton(
                  style: TextButton.styleFrom(
                    padding: EdgeInsets.zero,
                    alignment: AlignmentDirectional.centerStart,
                  ),
                  onPressed: _ending != null || !widget.enabled
                      ? null
                      : () => _end(link),
                  child: Text(
                    says.endLink,
                    semanticsLabel: date == null ? null : says.endLinkOf(date),
                  ),
                ),
              ],
            ),
          ),
        ],
      ),
    );
  }
}
