import 'dart:async';

import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'album_add.dart';

/// Asks a person whether to end their access to an album someone else shared with them.
///
/// The album's shares are read before anything is asked: leaving takes the person out of a
/// share with the whole household and then ends the shares that name them. Where the server
/// cannot do the first, the album says why it stays.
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

  /// The server could not take this account out of the household share.
  bool _stays = false;

  /// The album's owner left the household, so nobody can share it again.
  bool _behind = false;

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
    if (shares.own.isEmpty && shares.household.isEmpty) {
      widget.onLeft();
      return;
    }
    _behind = await _ownerGone();
    if (_current) _asked = shares;
  });

  /// Whether the owner is known to be no member any more.
  Future<bool> _ownerGone() async {
    final owner = widget.album.owner;
    if (owner == null) return false;
    try {
      final members = await HouseholdMembersClient(
        session: widget.session,
        httpClient: widget.httpClient,
        isCurrent: () => _current,
        onAuthenticationFailure: widget.onAuthenticationFailure,
      ).listMembers();
      return members.every((member) => member.id != owner);
    } on StubeProblem {
      return false;
    }
  }

  Future<void> _confirm(SharedWithMe asked) => _run(() async {
    final sharing = _sharing;
    widget.onLeaving(true);
    try {
      // The household first: should ending a named share then fail, leaving again ends it.
      for (final share in _stays ? const <String>[] : asked.household) {
        if (!await _leaveHousehold(sharing, share)) {
          if (!_current) return;
          _stays = true;
          if (asked.own.isEmpty) {
            _asked = null;
            _notice = _cannotLeave;
          }
          return;
        }
      }
      for (final share in asked.own) {
        await sharing.end(share);
      }
    } finally {
      if (mounted) widget.onLeaving(false);
    }
    if (_current) widget.onLeft();
  });

  /// False where [share] still reaches the account because it cannot be left.
  Future<bool> _leaveHousehold(SharingClient sharing, String share) async {
    try {
      await sharing.leave(share);
      return true;
    } on StubeProblem catch (problem) {
      if (problem.status != 404 && problem.status != 400) rethrow;
      // Gone already, or a server that knows no leaving: what still reaches tells them apart.
      final now = await sharing.withMe(widget.album.id);
      return !now.household.contains(share);
    }
  }

  String get _cannotLeave =>
      '“${widget.album.title}” is shared with everyone in the household, '
      'so you cannot leave it.';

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
    if (photos == null) return '';
    final until = _behind ? '' : ', until the album is shared with you again';
    return ' Others will no longer see $photos you added$until.';
  }

  String _question(SharedWithMe asked) {
    final title = 'Leave “${widget.album.title}”?';
    if (_stays) {
      return '$title It is also shared with everyone in the household, '
          'so you will still see it.';
    }
    final forGood = _behind
        ? ' Nobody can share it with you again, so this cannot be undone.'
        : '';
    return '$title You will no longer see it.$_lost$forGood';
  }

  @override
  Widget build(BuildContext context) {
    final asked = _asked;
    final ready = widget.enabled && !_busy;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        if (asked != null) Text(_question(asked)),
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
