import 'dart:async';

import 'package:flutter/services.dart' show LogicalKeyboardKey;
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'album_page.dart';

/// What the share screen shows, read together so names, shares and the count agree.
typedef _Sharing = ({
  List<HouseholdMember> members,
  List<ObjectShare> shares,
  int? notShown,
});

/// Lets the owner of an album choose who in the household can look at it.
///
/// It offers household members and the household itself; guests, groups, links and roles that
/// may change an album are not offered.
class AlbumShareView extends StatefulWidget {
  /// Creates the screen for [album].
  const AlbumShareView({
    required this.album,
    required this.session,
    required this.httpClient,
    required this.isSessionActive,
    required this.onAuthenticationFailure,
    required this.onRetryAfter,
    required this.onChanged,
    required this.onBack,
    this.enabled = true,
    this.fillsPage = false,
    super.key,
  });

  /// The account's own album.
  final PhotosAlbumSummary album;

  /// The account that owns the album.
  final AccountSession session;

  /// Shared HTTP transport.
  final http.Client httpClient;

  /// Confirms requests still belong to this session.
  final bool Function(AccountSession session) isSessionActive;

  /// Ends the expired account through its account-scoped sign-out path.
  final Future<void> Function(AccountSession session) onAuthenticationFailure;

  /// Called with the time the server asks to wait.
  final ValueChanged<Duration> onRetryAfter;

  /// Called after someone got or lost access.
  final VoidCallback onChanged;

  /// Returns to the album.
  final VoidCallback onBack;

  /// Whether requests may be sent now.
  final bool enabled;

  /// Whether the view has the height of a page to itself; see [AlbumPage.fills].
  final bool fillsPage;

  @override
  State<AlbumShareView> createState() => _AlbumShareViewState();
}

class _AlbumShareViewState extends State<AlbumShareView> {
  static const _everyone = 'Everyone in the household';

  final _back = FocusNode();
  _Sharing? _sharing;
  String? _notice;
  bool _failed = false;
  bool _busy = false;

  bool get _current => mounted && widget.isSessionActive(widget.session);

  SharingClient get _client => SharingClient.forSession(
    widget.session,
    httpClient: widget.httpClient,
    isCurrent: () => _current,
    onAuthenticationFailure: widget.onAuthenticationFailure,
  );

  @override
  void initState() {
    super.initState();
    unawaited(_run(() async {}, failure: _loadFailure));
  }

  @override
  void dispose() {
    _back.dispose();
    super.dispose();
  }

  static const _loadFailure = 'Could not read who can see this album.';

  Future<_Sharing> _read() async {
    final (members, shares, album) = await (
      HouseholdMembersClient(
        session: widget.session,
        httpClient: widget.httpClient,
        isCurrent: () => _current,
        onAuthenticationFailure: widget.onAuthenticationFailure,
      ).listMembers(),
      _client.shares(widget.album.id),
      OwnerAlbumContentsClient(
        session: widget.session,
        httpClient: widget.httpClient,
        isCurrent: () => _current,
        onAuthenticationFailure: widget.onAuthenticationFailure,
      ).album(widget.album.id),
    ).wait;
    return (members: members, shares: shares, notShown: album.notShownToOthers);
  }

  /// Runs [change] and reads the sharing again, so the screen only ever shows what the server
  /// says.
  Future<void> _run(
    Future<void> Function() change, {
    required String failure,
    String? done,
  }) async {
    if (_busy || !widget.enabled) return;
    setState(() {
      _busy = true;
      _notice = null;
    });
    var message = failure;
    try {
      await change();
      if (!_current) return;
      if (done != null) widget.onChanged();
      message = _loadFailure;
      final sharing = await _read();
      if (!_current) return;
      _sharing = sharing;
      _notice = done;
      _failed = false;
    } on Object catch (error) {
      if (!_current) return;
      final problem = _problem(error);
      if (problem?.retryAfter case final delay? when delay > Duration.zero) {
        widget.onRetryAfter(delay);
      }
      // Who has access is no longer known once a change went through and the reading failed.
      if (message == _loadFailure) _sharing = null;
      _notice = problem == null ? '$message Try again.' : problem.title;
      _failed = true;
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  static StubeProblem? _problem(Object error) => switch (error) {
    final StubeProblem problem => problem,
    ParallelWaitError(errors: (final a, final b, final c)) =>
      [a, b, c]
          .whereType<AsyncError>()
          .map((failed) => failed.error)
          .whereType<StubeProblem>()
          .firstOrNull,
    _ => null,
  };

  void _share(String subject, String name) => unawaited(
    _run(
      () => _client.shareToView(widget.album.id, subject: subject),
      failure: 'Could not share the album.',
      done: '$name can see this album now.',
    ),
  );

  void _remove(ObjectShare share, String name) => unawaited(
    _run(
      () => _client.end(share.id),
      failure: 'Could not remove access.',
      done: 'The album is no longer shared with $name.',
    ),
  );

  @override
  Widget build(BuildContext context) {
    final sharing = _sharing;
    final inset = _inset;
    return CallbackShortcuts(
      bindings: {
        const SingleActivator(LogicalKeyboardKey.escape): widget.onBack,
      },
      child: AlbumPage.rows(
        context,
        child: AlbumPage(
          fills: widget.fillsPage,
          bar: StubePageBar(
            primary: widget.fillsPage,
            title: 'Share “${widget.album.title}”',
            backLabel: 'Back to album',
            backFocus: _back,
            autofocusBack: true,
            onBack: widget.onBack,
          ),
          children: [
            Padding(
              padding: inset,
              child: Text(
                'People you share with can look at the photos and videos. They '
                'cannot add, change or remove any.',
                style: Theme.of(context).textTheme.bodyMedium?.copyWith(
                  color: Theme.of(context).colorScheme.onSurfaceVariant,
                ),
              ),
            ),
            if (_notice case final notice?)
              Padding(
                padding: inset,
                child: Semantics(
                  liveRegion: true,
                  child: _failed
                      ? StubeMessageBlock.error(message: notice)
                      : StubeMessageBlock.info(message: notice),
                ),
              ),
            if (_busy) const StubeLoading(label: 'Updating who can see it'),
            if (sharing != null)
              ..._people(sharing)
            else if (!_busy)
              TextButton(
                onPressed: widget.enabled
                    ? () => unawaited(_run(() async {}, failure: _loadFailure))
                    : null,
                child: const Text('Retry'),
              ),
          ],
        ),
      ),
    );
  }

  /// The side margin of the rows, for everything between them.
  EdgeInsets get _inset => AlbumPage.inset(context);

  List<Widget> _people(_Sharing sharing) {
    final household = widget.session.tokens.household;
    final names = {
      for (final member in sharing.members) member.id: member.displayName,
    };
    final shared = {for (final share in sharing.shares) share.subject};
    final withEveryone = shared.any(_isHousehold);
    final others = [
      for (final member in sharing.members)
        if (member.role != 'guest' &&
            member.id != widget.session.record.accountId &&
            !shared.contains(member.id))
          member,
    ];
    return [
      StubeSettingsGroup(
        title: 'Who can see it',
        children: [
          if (sharing.shares.isEmpty) const ListTile(title: Text('Only you')),
          for (final share in sharing.shares)
            _row(
              name: _isHousehold(share.subject)
                  ? _everyone
                  : names[share.subject] ?? 'Someone else',
              everyone: _isHousehold(share.subject),
              action: 'Remove',
              onPressed: (name) => _remove(share, name),
            ),
        ],
      ),
      if (sharing.shares.isNotEmpty)
        Padding(
          padding: _inset,
          child: StubeMessageBlock.info(message: _notShown(sharing.notShown)),
        ),
      if (!withEveryone && (household != null || others.isNotEmpty))
        StubeSettingsGroup(
          title: 'Share with',
          children: [
            for (final member in others)
              _row(
                name: member.displayName,
                action: 'Share',
                onPressed: (name) => _share(member.id, name),
              ),
            if (household != null)
              _row(
                name: _everyone,
                everyone: true,
                action: 'Share',
                onPressed: (name) => _share(household, name),
              ),
          ],
        ),
    ];
  }

  Widget _row({
    required String name,
    required String action,
    required ValueChanged<String> onPressed,
    bool everyone = false,
  }) => ListTile(
    title: Text(name),
    subtitle: everyone
        ? const Text('Also people who join later. Guests cannot see it.')
        : null,
    trailing: TextButton(
      onPressed: _busy || !widget.enabled ? null : () => onPressed(name),
      child: Text(action, semanticsLabel: '$action: $name'),
    ),
  );

  static bool _isHousehold(String subject) =>
      subject.startsWith('stube:core:household:');

  static String _notShown(int? count) => switch (count) {
    // The server leaves the count out for a library too large to count.
    null =>
      'Others only see photos you can edit and have not hidden, so they may '
          'not see all of them.',
    0 => 'Others see every photo in this album.',
    1 =>
      '1 photo is not shown to others. They only see photos you can edit and '
          'have not hidden.',
    _ =>
      '$count photos are not shown to others. They only see photos you can '
          'edit and have not hidden.',
  };
}
