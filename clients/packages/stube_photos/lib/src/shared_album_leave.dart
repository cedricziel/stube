import 'dart:async';

import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'album_add.dart';

/// Asks a person whether to end their access to an album someone else shared with them.
///
/// Only a share that names the person can be ended by them, so the album's shares are read
/// before anything is asked, and an album for the whole household says why it stays.
class SharedAlbumLeave extends StatefulWidget {
  /// Creates the question for [album].
  const SharedAlbumLeave({
    required this.album,
    required this.session,
    required this.httpClient,
    required this.isSessionActive,
    required this.onAuthenticationFailure,
    required this.onRetryAfter,
    required this.onLeft,
    required this.onCancel,
    required this.onLeaving,
    this.enabled = true,
    this.ownPhotos,
    super.key,
  });

  /// The album that is shared with this account.
  final PhotosAlbumSummary album;

  /// The account that leaves.
  final AccountSession session;

  /// Shared HTTP transport.
  final http.Client httpClient;

  /// Confirms requests still belong to this session.
  final bool Function(AccountSession session) isSessionActive;

  /// Ends the expired account through its account-scoped sign-out path.
  final Future<void> Function(AccountSession session) onAuthenticationFailure;

  /// Called with the time the server asks to wait.
  final ValueChanged<Duration> onRetryAfter;

  /// Called once no share names the account any more.
  final VoidCallback onLeft;

  /// Called when the person keeps the album.
  final VoidCallback onCancel;

  /// Called when ending the shares starts and when it is over; the question must stay meanwhile.
  final ValueChanged<bool> onLeaving;

  /// Whether requests may be sent now.
  final bool enabled;

  /// How many of the loaded photos this account added, and whether all are loaded. Null where the
  /// server does not say who added what.
  final ({int count, bool video, bool complete})? ownPhotos;

  @override
  State<SharedAlbumLeave> createState() => _SharedAlbumLeaveState();
}

class _SharedAlbumLeaveState extends State<SharedAlbumLeave> {
  SharedWithMe? _asked;
  String? _notice;
  bool _failed = false;
  bool _busy = false;

  bool get _current => mounted && widget.isSessionActive(widget.session);

  SharingClient get _sharing => SharingClient.forSession(
    widget.session,
    httpClient: widget.httpClient,
    isCurrent: () => _current,
    onAuthenticationFailure: widget.onAuthenticationFailure,
  );

  @override
  void initState() {
    super.initState();
    unawaited(_ask());
  }

  Future<void> _run(Future<void> Function() action) async {
    if (_busy || !widget.enabled) return;
    setState(() {
      _busy = true;
      _notice = null;
      _failed = false;
    });
    try {
      await action();
    } on Object catch (error) {
      if (!_current) return;
      final problem = error is StubeProblem ? error : null;
      if (problem?.retryAfter case final delay? when delay > Duration.zero) {
        widget.onRetryAfter(delay);
      }
      _failed = true;
      _notice = problem?.title ?? 'Could not leave the album. Try again.';
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _ask() => _run(() async {
    final shares = await _sharing.withMe(widget.album.id);
    if (!_current) return;
    if (shares.own.isNotEmpty) {
      _asked = shares;
    } else if (shares.others) {
      _notice =
          '“${widget.album.title}” is shared with everyone in the household, '
          'so you cannot leave it.';
    } else {
      widget.onLeft();
    }
  });

  Future<void> _confirm(SharedWithMe asked) => _run(() async {
    final sharing = _sharing;
    widget.onLeaving(true);
    try {
      for (final share in asked.own) {
        await sharing.end(share);
      }
    } finally {
      if (mounted) widget.onLeaving(false);
    }
    if (_current) widget.onLeft();
  });

  /// What others stop seeing when this account no longer sees the album.
  String get _lost {
    final own = widget.ownPhotos;
    final photos = switch (own) {
      null || (count: 0, video: _, complete: true) => null,
      (count: 0, video: _, complete: false) => 'any photos',
      (:final count, :final video, complete: false) =>
        'at least ${albumItemWords(count, video: video)}',
      (count: 1, :final video, complete: true) =>
        'the ${video ? 'video' : 'photo'}',
      (:final count, :final video, complete: true) =>
        'the ${albumItemWords(count, video: video)}',
    };
    return photos == null
        ? ''
        : ' Others will no longer see $photos you added, until the album is '
              'shared with you again.';
  }

  @override
  Widget build(BuildContext context) {
    final asked = _asked;
    final ready = widget.enabled && !_busy;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        if (asked != null)
          Text(
            'Leave “${widget.album.title}”? '
            '${asked.others ? 'It is also shared with everyone in the household, so you will still see it.' : 'You will no longer see it.$_lost'}',
          ),
        if (_notice case final notice?)
          Semantics(liveRegion: true, child: Text(notice)),
        if (_busy)
          StubeLoading(
            label: asked == null
                ? 'Checking how it is shared'
                : 'Leaving the album',
          )
        else
          Wrap(
            children: [
              TextButton(
                autofocus: true,
                onPressed: widget.onCancel,
                child: Text(asked == null && !_failed ? 'OK' : 'Cancel'),
              ),
              if (asked != null)
                TextButton(
                  onPressed: ready ? () => _confirm(asked) : null,
                  child: const Text('Leave'),
                )
              else if (_failed)
                TextButton(
                  onPressed: ready ? _ask : null,
                  child: const Text('Try again'),
                ),
            ],
          ),
      ],
    );
  }
}
