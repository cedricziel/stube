import 'dart:async';

import 'package:flutter/services.dart' show LogicalKeyboardKey;
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'album_page.dart';
import 'album_sharing.dart';

/// What the share screen shows, read together so names, shares and the count agree.
typedef _Sharing = ({
  List<HouseholdMember> members,
  List<AlbumShare> shares,
  int? notShown,
  bool adding,
});

/// Lets the owner of an album choose who in the household can look at it.
///
/// It offers household members and the household itself; guests, groups, links and roles that
/// may manage an album are not offered. Where the server lets others add, each has a role.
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
    this.sharing,
    this.filledByBackup,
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

  /// Where the shares are read and changed; the session's server when null.
  final AlbumSharing? sharing;

  /// Whether this device's backup puts new photos into an album; null where there is none.
  final Future<bool> Function(String album)? filledByBackup;

  @override
  State<AlbumShareView> createState() => _AlbumShareViewState();
}

enum _BackupCheck { checking, failed, fills, clear }

class _AlbumShareViewState extends State<AlbumShareView> {
  static const _everyone = 'Everyone in the household';

  final _back = FocusNode();
  _Sharing? _sharing;
  String? _notice;
  bool _failed = false;
  bool _busy = false;

  /// The share whose role is being changed, and the one a change failed for.
  String? _changing;
  String? _failedRow;

  /// The roles chosen for people the album is not shared with yet.
  final _picked = <String, AlbumRole>{};

  bool get _current => mounted && widget.isSessionActive(widget.session);

  SharingClient get _client => SharingClient.forSession(
    widget.session,
    httpClient: widget.httpClient,
    isCurrent: () => _current,
    onAuthenticationFailure: widget.onAuthenticationFailure,
  );

  AlbumSharing get _repository =>
      widget.sharing ??
      CoreAlbumSharing(
        _client,
        OwnerAlbumContentsClient(
          session: widget.session,
          httpClient: widget.httpClient,
          isCurrent: () => _current,
          onAuthenticationFailure: widget.onAuthenticationFailure,
        ),
      );

  bool get _adding => _sharing?.adding ?? false;

  _BackupCheck _backup = _BackupCheck.checking;

  @override
  void initState() {
    super.initState();
    unawaited(_askBackup());
    unawaited(_run(() async {}, failure: _loadFailure));
  }

  Future<void> _askBackup() async {
    final lookup = widget.filledByBackup;
    if (lookup == null) {
      _backup = _BackupCheck.clear;
      return;
    }
    try {
      final fills = await lookup(widget.album.id);
      if (_current) {
        setState(
          () => _backup = fills ? _BackupCheck.fills : _BackupCheck.clear,
        );
      }
    } on Object {
      if (_current) setState(() => _backup = _BackupCheck.failed);
    }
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
      _repository.shares(widget.album.id),
      _repository.album(widget.album.id),
    ).wait;
    return (
      members: members,
      shares: shares,
      notShown: album.notShown,
      adding: album.offersAdding,
    );
  }

  /// Runs [change] and reads the sharing again, so the screen only ever shows what the server
  /// says. [done] is worded after that reading.
  Future<void> _run(
    Future<void> Function() change, {
    required String failure,
    String Function()? done,
    String? row,
  }) async {
    if (_busy || !widget.enabled) return;
    setState(() {
      _busy = true;
      _notice = null;
      _changing = row;
      _failedRow = null;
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
      _notice = done?.call();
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
      _failedRow = row;
    } finally {
      if (mounted) {
        setState(() {
          _busy = false;
          _changing = null;
        });
      }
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

  void _share(String subject, String name) {
    final role = _picked[subject] ?? AlbumRole.view;
    unawaited(
      _run(
        () async {
          await _repository.share(
            widget.album.id,
            subject: subject,
            role: role,
          );
          _picked.remove(subject);
        },
        failure: 'Could not share the album.',
        done: () => role == AlbumRole.add
            ? '$name can see this album and add to it now.'
            : '$name can see this album now.',
      ),
    );
  }

  Future<void> _remove(AlbumShare share, String name) async {
    final stop = await showDialog<bool>(
      context: context,
      builder: (dialog) => AlertDialog(
        title: Text(
          _isHousehold(share.subject)
              ? 'Stop sharing with everyone in the household?'
              : 'Stop sharing with $name?',
        ),
        content: Text(_afterStopping(share)),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(dialog, false),
            child: const Text('Cancel'),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(dialog, true),
            child: const Text('Stop sharing'),
          ),
        ],
      ),
    );
    if (!_current || stop != true) return;
    await _run(
      () => _repository.end(share.id),
      failure: 'Could not remove access.',
      done: () => _removed(share.subject, name),
    );
  }

  /// What to say once the share with [subject] is gone.
  /// Who keeps the album once [share] is gone, so the question claims no more than happens.
  String _afterStopping(AlbumShare share) {
    final shares = _sharing?.shares ?? const <AlbumShare>[];
    if (_stillCovered(share.subject)) {
      final everyone = shares.firstWhere((s) => _isHousehold(s.subject));
      final losesAdding =
          share.role == AlbumRole.add && everyone.role == AlbumRole.view;
      return 'They can still see the album through “$_everyone”.'
          '${losesAdding ? ' They can no longer add to it.' : ''}';
    }
    if (_isHousehold(share.subject) &&
        shares.any((s) => !_isHousehold(s.subject))) {
      return 'People you chose by name keep the album. The others lose it, '
          'and what they added is no longer shown. Copies they saved stay '
          'with them.';
    }
    return 'They lose the album, and the others no longer see what they '
        'added. Copies they saved stay with them.';
  }

  String _removed(String subject, String name) => _stillCovered(subject)
      ? '$name can still see this album through “$_everyone”.'
      : 'The album is no longer shared with $name.';

  /// Whether the household's share reaches [subject], a person who is not a guest.
  bool _stillCovered(String subject) =>
      !_isHousehold(subject) &&
      (_sharing?.shares.any((share) => _isHousehold(share.subject)) ?? false) &&
      (_sharing?.members.any(
            (member) => member.id == subject && member.role != 'guest',
          ) ??
          false);

  Future<AlbumRole?> _chooseRole(String name, AlbumRole current) =>
      showStubeChoiceSheet<AlbumRole, AlbumRole>(
        context: context,
        title: 'Access for $name',
        choices: AlbumRole.values,
        labelOf: (role) => role.label,
        row: (sheet, role) => ListTile(
          title: Text(role.label),
          subtitle: Text(switch (role) {
            AlbumRole.view => 'Look at and save the photos.',
            AlbumRole.add => 'Also add their own photos and take them out.',
          }),
          selected: role == current,
          trailing: role == current ? const StubeIcon('check') : null,
          onTap: () => Navigator.pop(sheet, role),
        ),
      );

  Future<void> _changeRole(AlbumShare share, String name) async {
    final current = share.role!;
    final role = await _chooseRole(name, current);
    if (!_current || role == null || role == current) return;
    var outcome = RoleChange.done;
    await _run(
      () async {
        outcome = await _repository.setRole(widget.album.id, share, role);
      },
      failure: 'The access for $name could not be changed.',
      done: () => switch (outcome) {
        RoleChange.done => '$name is set to “${role.label}”.',
        RoleChange.removed => [
          'Access for $name was removed meanwhile, so it was not changed.',
          if (_stillCovered(share.subject)) _removed(share.subject, name),
        ].join(' '),
        RoleChange.changed =>
          'Access for $name was changed meanwhile. Check it and choose again.',
      },
      row: share.id,
    );
    // Said at the person's row, where the choice is made again.
    if (mounted && outcome == RoleChange.changed && _notice != null) {
      setState(() {
        _failed = true;
        _failedRow = share.id;
      });
    }
  }

  Future<void> _pickRole(String subject, String name) async {
    final role = await _chooseRole(name, _picked[subject] ?? AlbumRole.view);
    if (mounted && role != null) setState(() => _picked[subject] = role);
  }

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
            if (_sharing != null)
              Padding(
                padding: inset,
                child: Text(
                  _adding
                      ? 'People you share with can look at the photos and videos. '
                            'With “Can view and add” they can also add their own '
                            'and take those out again.'
                      : 'People you share with can look at the photos and videos. '
                            'They cannot add, change or remove any.',
                  style: Theme.of(context).textTheme.bodyMedium?.copyWith(
                    color: Theme.of(context).colorScheme.onSurfaceVariant,
                  ),
                ),
              ),
            if (_notice case final notice?
                when _failedRow == null || sharing == null)
              _message(notice, error: _failed),
            // Known from this phone, so said even when who has access could not be read.
            if (_backup == _BackupCheck.clear)
              Padding(
                padding: inset.add(
                  EdgeInsets.only(
                    top: Theme.of(context).extension<StubeTokens>()!.space3,
                  ),
                ),
                child: Text(
                  'If a phone or tablet’s backup fills this album, new photos and '
                  'videos are added and shared too, with their location.',
                  style: Theme.of(context).textTheme.bodySmall?.copyWith(
                    color: Theme.of(context).colorScheme.onSurfaceVariant,
                  ),
                ),
              ),
            if (_backup == _BackupCheck.checking && sharing != null)
              _message(
                'Checking whether backup adds photos and videos to this album…',
                error: false,
              ),
            if (_backup == _BackupCheck.failed) ...[
              _message(
                'Could not check whether backup adds photos and videos to this album. '
                'Check again before sharing with anyone new.',
                error: true,
              ),
              TextButton(
                onPressed: () {
                  setState(() => _backup = _BackupCheck.checking);
                  unawaited(_askBackup());
                },
                child: const Text('Retry backup check'),
              ),
            ],
            if (_backup == _BackupCheck.fills)
              Padding(
                padding: inset.add(
                  EdgeInsets.only(
                    top: Theme.of(context).extension<StubeTokens>()!.space3,
                  ),
                ),
                child: Semantics(
                  liveRegion: true,
                  child: const StubeMessageBlock.info(
                    message:
                        'Backup adds new photos and videos from your phone or tablet’s '
                        'album to this album. Everyone it is shared with sees them, '
                        'with the location they carry.',
                  ),
                ),
              ),
            if (_busy && _changing == null)
              const StubeLoading(label: 'Updating who can see it'),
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

  Widget _message(String text, {required bool error}) => Padding(
    padding: _inset,
    child: Semantics(
      liveRegion: true,
      child: error
          ? StubeMessageBlock.error(message: text)
          : StubeMessageBlock.info(message: text),
    ),
  );

  List<Widget> _people(_Sharing sharing) {
    final roles = sharing.adding;
    final household = widget.session.tokens.household;
    final members = {for (final member in sharing.members) member.id: member};
    final shared = {for (final share in sharing.shares) share.subject};
    final everyone = sharing.shares
        .where((share) => _isHousehold(share.subject))
        .firstOrNull;
    final shares = roles
        ? [...sharing.shares.where((share) => share != everyone), ?everyone]
        : sharing.shares;
    final others = [
      for (final member in sharing.members)
        if (member.role != 'guest' &&
            member.id != widget.session.record.accountId &&
            !shared.contains(member.id))
          member,
    ];
    // Someone can still be given more than everyone has.
    final offerPeople =
        everyone == null || (roles && everyone.role == AlbumRole.view);
    final offerEveryone = everyone == null && household != null;
    return [
      StubeSettingsGroup(
        title: 'Who can see it',
        children: [
          // Guest links are not listed here, so this speaks for home alone.
          if (shares.isEmpty)
            const ListTile(title: Text('Not shared with anyone at home')),
          for (final share in shares)
            _sharedRow(
              share,
              name: _isHousehold(share.subject)
                  ? _everyone
                  : members[share.subject]?.displayName ?? 'Someone else',
              householdAdds:
                  roles &&
                  everyone?.role == AlbumRole.add &&
                  share.role == AlbumRole.view &&
                  !const {null, 'guest'}.contains(members[share.subject]?.role),
            ),
        ],
      ),
      if (sharing.shares.isNotEmpty)
        Padding(
          padding: _inset,
          child: StubeMessageBlock.info(message: _notShown(sharing.notShown)),
        ),
      if ((_backup == _BackupCheck.clear || _backup == _BackupCheck.fills) &&
          (offerEveryone || (offerPeople && others.isNotEmpty)))
        StubeSettingsGroup(
          title: 'Share with',
          children: [
            if (offerPeople)
              for (final member in others)
                _candidateRow(member.id, member.displayName),
            if (offerEveryone) _candidateRow(household, _everyone),
          ],
        ),
    ];
  }

  Widget _sharedRow(
    AlbumShare share, {
    required String name,
    required bool householdAdds,
  }) {
    final changing = _changing == share.id;
    return Column(
      key: ValueKey(share.id),
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        _row(
          name: name,
          everyone: _isHousehold(share.subject),
          action: 'Remove',
          onPressed: (name) => unawaited(_remove(share, name)),
        ),
        if (_adding)
          if (share.role case final role?)
            _roleButton(
              name,
              role,
              // Stays enabled during its own change to keep keyboard focus.
              changing
                  ? () {}
                  : _busy || !widget.enabled
                  ? null
                  : () => unawaited(_changeRole(share, name)),
            ),
        if (householdAdds)
          Padding(
            padding: _inset,
            child: const StubeMessageBlock.info(
              message: 'Can view and add through “$_everyone”',
            ),
          ),
        if (changing)
          Semantics(
            liveRegion: true,
            child: StubeProgressRow(
              label: 'Changing access for $name',
              done: 0,
              total: null,
            ),
          ),
        if (_failedRow == share.id)
          if (_notice case final notice?) _message(notice, error: true),
      ],
    );
  }

  Widget _candidateRow(String subject, String name) => Column(
    key: ValueKey(subject),
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      _row(
        name: name,
        everyone: _isHousehold(subject),
        action: 'Share',
        onPressed: (name) => _share(subject, name),
      ),
      if (_adding)
        _roleButton(
          name,
          _picked[subject] ?? AlbumRole.view,
          _busy || !widget.enabled
              ? null
              : () => unawaited(_pickRole(subject, name)),
        ),
    ],
  );

  Widget _roleButton(String name, AlbumRole role, VoidCallback? onPressed) =>
      Padding(
        padding: _inset.copyWith(
          bottom: Theme.of(context).extension<StubeTokens>()!.space2,
        ),
        child: Align(
          alignment: AlignmentDirectional.centerStart,
          child: OutlinedButton(
            style: touchTarget(),
            onPressed: onPressed,
            child: Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                Flexible(
                  child: Text(
                    role.label,
                    semanticsLabel: 'Access for $name: ${role.label}',
                  ),
                ),
                const StubeIcon('chevron-down'),
              ],
            ),
          ),
        ),
      );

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
