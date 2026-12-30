import 'dart:async';

import 'package:flutter/services.dart' show LogicalKeyboardKey;
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'album_page.dart';
import 'album_sharing.dart';
import 'texts/album_page_words.dart';
import 'texts/album_share_words.dart';
import 'texts/album_words.dart';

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
  final _back = FocusNode();
  _Sharing? _sharing;
  AlbumShareText? _notice;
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

  static String _loadFailure(AlbumShareWords says) => says.notRead;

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
    required AlbumShareText failure,
    AlbumShareText Function()? done,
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
      final failed = message;
      _notice = (says) => says.failure(problem, failed(says));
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

  void _share(String subject, String? name) {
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
        failure: (says) => says.notShared,
        done: () =>
            (says) => says.canSee(name, add: role == AlbumRole.add),
      ),
    );
  }

  Future<void> _remove(AlbumShare share, String? name) async {
    final says = AlbumShareWords.of(context);
    final cancel = AlbumWords.of(context).cancel;
    final stop = await showDialog<bool>(
      context: context,
      barrierLabel: StubeTranslated.materialOf(context)
          .modalBarrierDismissLabel,
      builder: (dialog) => StubeTranslated(
        child: AlertDialog(
          title: Text(says.stopQuestion(name)),
          content: Text(_afterStopping(share, says)),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(dialog, false),
              child: Text(cancel),
            ),
            FilledButton(
              onPressed: () => Navigator.pop(dialog, true),
              child: Text(says.stop),
            ),
          ],
        ),
      ),
    );
    if (!_current || stop != true) return;
    await _run(
      () => _repository.end(share.id),
      failure: (says) => says.notRemoved,
      done: () => _removed(share.subject, name),
    );
  }

  /// Who keeps the album once [share] is gone, so the question claims no more than happens.
  String _afterStopping(AlbumShare share, AlbumShareWords says) {
    final shares = _sharing?.shares ?? const <AlbumShare>[];
    if (_stillCovered(share.subject)) {
      final everyone = shares.firstWhere((s) => _isHousehold(s.subject));
      return says.keepsThroughEveryone(
        losesAdding:
            share.role == AlbumRole.add && everyone.role == AlbumRole.view,
      );
    }
    return _isHousehold(share.subject) &&
            shares.any((s) => !_isHousehold(s.subject))
        ? says.namedKeep
        : says.accessEnds;
  }

  /// What to say once the share with [subject] is gone.
  AlbumShareText _removed(String subject, String? name) =>
      _stillCovered(subject)
      ? (says) => says.stillSees(name)
      : (says) => says.noLongerShared(name);

  /// Whether the household's share reaches [subject], a person who is not a guest.
  bool _stillCovered(String subject) =>
      !_isHousehold(subject) &&
      (_sharing?.shares.any((share) => _isHousehold(share.subject)) ?? false) &&
      (_sharing?.members.any(
            (member) => member.id == subject && member.role != 'guest',
          ) ??
          false);

  Future<AlbumRole?> _chooseRole(String? name, AlbumRole current) {
    final says = AlbumShareWords.of(context);
    return showStubeChoiceSheet<AlbumRole, AlbumRole>(
      context: context,
      title: says.access(name),
      choices: AlbumRole.values,
      labelOf: says.role,
      row: (sheet, role) => ListTile(
        title: Text(says.role(role)),
        subtitle: Text(says.roleMeaning(role)),
        selected: role == current,
        trailing: role == current ? const StubeIcon('check') : null,
        onTap: () => Navigator.pop(sheet, role),
      ),
    );
  }

  Future<void> _changeRole(AlbumShare share, String? name) async {
    final current = share.role!;
    final role = await _chooseRole(name, current);
    if (!_current || role == null || role == current) return;
    var outcome = RoleChange.done;
    await _run(
      () async {
        outcome = await _repository.setRole(widget.album.id, share, role);
      },
      failure: (says) => says.notChanged(name),
      done: () => switch (outcome) {
        RoleChange.done => (says) => says.roleSet(name, role),
        RoleChange.removed when _stillCovered(share.subject) => (
          says,
        ) => '${says.removedMeanwhile(name)} ${says.stillSees(name)}',
        RoleChange.removed => (says) => says.removedMeanwhile(name),
        RoleChange.changed => (says) => says.changedMeanwhile(name),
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

  Future<void> _pickRole(String subject, String? name) async {
    final role = await _chooseRole(name, _picked[subject] ?? AlbumRole.view);
    if (mounted && role != null) setState(() => _picked[subject] = role);
  }

  @override
  Widget build(BuildContext context) {
    final says = _says;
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
            title: says.title(widget.album.title),
            backLabel: AlbumWords.of(context).backToAlbum,
            backFocus: _back,
            autofocusBack: true,
            onBack: widget.onBack,
          ),
          children: [
            // At large text it follows the people, so that they are on screen.
            if (sharing != null && !stubeLargeText(context)) _intro(sharing),
            if (_notice case final notice?
                when _failedRow == null || sharing == null)
              _message(notice(says), error: _failed),
            // Known from this phone, so said even when who has access could not be read.
            if (_backup == _BackupCheck.clear)
              Padding(
                padding: inset.add(
                  EdgeInsets.only(
                    top: Theme.of(context).extension<StubeTokens>()!.space3,
                  ),
                ),
                child: Text(
                  says.backupMayFill,
                  style: Theme.of(context).textTheme.bodySmall?.copyWith(
                    color: Theme.of(context).colorScheme.onSurfaceVariant,
                  ),
                ),
              ),
            if (_backup == _BackupCheck.checking && sharing != null)
              _message(says.checkingBackup, error: false),
            if (_backup == _BackupCheck.failed) ...[
              _message(says.backupUnknown, error: true),
              TextButton(
                onPressed: () {
                  setState(() => _backup = _BackupCheck.checking);
                  unawaited(_askBackup());
                },
                child: Text(says.checkBackupAgain),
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
                  child: StubeMessageBlock.info(message: says.backupFills),
                ),
              ),
            if (_busy && _changing == null) StubeLoading(label: says.updating),
            if (sharing != null)
              ..._people(sharing)
            else if (!_busy)
              TextButton(
                onPressed: widget.enabled
                    ? () => unawaited(_run(() async {}, failure: _loadFailure))
                    : null,
                child: Text(AlbumWords.of(context).reload),
              ),
            if (sharing != null && stubeLargeText(context)) ...[
              if (sharing.shares.isNotEmpty) _notShown(sharing),
              _intro(sharing),
            ],
          ],
        ),
      ),
    );
  }

  Widget _intro(_Sharing sharing) => Padding(
    padding: _inset,
    child: Text(
      _says.intro(adding: sharing.adding),
      style: Theme.of(context).textTheme.bodyMedium
          ?.copyWith(color: Theme.of(context).colorScheme.onSurfaceVariant),
    ),
  );

  Widget _notShown(_Sharing sharing) => Padding(
    padding: _inset,
    child: StubeMessageBlock.info(message: _says.notShown(sharing.notShown)),
  );

  AlbumShareWords get _says => AlbumShareWords.of(context);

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
        title: _says.whoSees,
        children: [
          // Guest links are not listed here, so this speaks for home alone.
          if (shares.isEmpty)
            ListTile(title: Text(AlbumPageWords.of(context).notShared)),
          for (final share in shares)
            _sharedRow(
              share,
              name: _isHousehold(share.subject)
                  ? null
                  : members[share.subject]?.displayName ?? _says.someoneElse,
              householdAdds:
                  roles &&
                  everyone?.role == AlbumRole.add &&
                  share.role == AlbumRole.view &&
                  !const {null, 'guest'}.contains(members[share.subject]?.role),
            ),
        ],
      ),
      if (sharing.shares.isNotEmpty && !stubeLargeText(context))
        _notShown(sharing),
      if ((_backup == _BackupCheck.clear || _backup == _BackupCheck.fills) &&
          (offerEveryone || (offerPeople && others.isNotEmpty)))
        StubeSettingsGroup(
          title: _says.shareWith,
          children: [
            if (offerPeople)
              for (final member in others)
                _candidateRow(member.id, member.displayName),
            if (offerEveryone) _candidateRow(household, null),
          ],
        ),
    ];
  }

  Widget _sharedRow(
    AlbumShare share, {
    required String? name,
    required bool householdAdds,
  }) {
    final changing = _changing == share.id;
    return Column(
      key: ValueKey(share.id),
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        _row(
          name: name,
          action: _says.remove,
          onPressed: () => unawaited(_remove(share, name)),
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
            child: StubeMessageBlock.info(message: _says.addsThroughEveryone),
          ),
        if (changing)
          Semantics(
            liveRegion: true,
            child: StubeProgressRow(
              label: _says.changing(name),
              done: 0,
              total: null,
            ),
          ),
        if (_failedRow == share.id)
          if (_notice case final notice?) _message(notice(_says), error: true),
      ],
    );
  }

  Widget _candidateRow(String subject, String? name) => Column(
    key: ValueKey(subject),
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      _row(
        name: name,
        action: _says.share,
        onPressed: () => _share(subject, name),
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

  Widget _roleButton(String? name, AlbumRole role, VoidCallback? onPressed) =>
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
                    _says.role(role),
                    semanticsLabel:
                        '${_says.access(name)}: ${_says.role(role)}',
                  ),
                ),
                const StubeIcon('chevron-down'),
              ],
            ),
          ),
        ),
      );

  Widget _row({
    required String? name,
    required String action,
    required VoidCallback onPressed,
  }) => ListTile(
    title: Text(name ?? _says.everyone),
    subtitle: name == null ? Text(_says.everyoneMeaning) : null,
    trailing: TextButton(
      onPressed: _busy || !widget.enabled ? null : onPressed,
      child: Text(action, semanticsLabel: '$action: ${name ?? _says.everyone}'),
    ),
  );

  static bool _isHousehold(String subject) =>
      subject.startsWith('stube:core:household:');
}
