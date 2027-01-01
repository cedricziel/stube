part of 'tables.dart';

enum _ShareErrorKind {
  couldNotLoadSharing,
  couldNotLoadMembers,
  sharingChanged,
  sharingFailed,
  server,
}

typedef _ShareError = ({_ShareErrorKind kind, StubeProblem? problem});

_ShareError _localShareError(_ShareErrorKind kind) =>
    (kind: kind, problem: null);

_ShareError _serverShareError(StubeProblem problem) =>
    (kind: _ShareErrorKind.server, problem: problem);

String _shareErrorText(_TablesCopy copy, _ShareError error) =>
    switch (error.kind) {
      _ShareErrorKind.couldNotLoadSharing => copy.couldNotLoadSharing,
      _ShareErrorKind.couldNotLoadMembers => copy.couldNotLoadMembers,
      _ShareErrorKind.sharingChanged => copy.sharingChanged,
      _ShareErrorKind.sharingFailed => copy.sharingFailed,
      _ShareErrorKind.server => _problemText(copy, error.problem!),
    };

class _SharePanel extends StatefulWidget {
  const _SharePanel({
    required this.api,
    required this.client,
    required this.copy,
    required this.table,
    required this.accountId,
    required this.isCurrent,
    required this.onUpdated,
    required this.onLost,
    required this.onClose,
  });

  final TablesApi api;
  final StubeClient client;
  final _TablesCopy copy;
  final HouseholdTable table;
  final String? accountId;
  final bool Function() isCurrent;
  final ValueChanged<HouseholdTable> onUpdated;
  final void Function(StubeProblem) onLost;
  final VoidCallback onClose;

  @override
  State<_SharePanel> createState() => _SharePanelState();
}

class _SharePanelState extends State<_SharePanel> {
  late HouseholdTable _base = widget.table;
  late _TablesCopy _copy = widget.copy;
  List<TableMember>? _grants;
  bool _grantsLoading = true;
  _ShareError? _grantsProblem;
  List<HouseholdMember>? _roster;
  bool _rosterLoading = true;
  _ShareError? _rosterProblem;
  bool _stale = false;
  bool _busy = false;
  _ShareError? _failed;
  String? _picked;
  TableGrantRole _role = TableGrantRole.reader;
  int _grantsRun = 0;
  int _rosterRun = 0;

  bool _alive() => mounted && widget.isCurrent();

  bool _active(int run) => _alive() && run == _grantsRun;

  void _dropPickedIfNotCandidate(List<TableMember> grants) {
    final picked = _picked;
    if (picked == null) return;
    final roster = _roster;
    final candidate =
        roster != null &&
        picked != widget.accountId &&
        roster.any((member) => member.id == picked) &&
        !grants.any((grant) => grant.accountId == picked);
    if (!candidate) _picked = null;
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _copy = _TablesCopy.of(StubeLanguageScope.of(context).tag);
  }

  @override
  void initState() {
    super.initState();
    unawaited(_loadGrants(markLoading: false));
    unawaited(_loadRoster(markLoading: false));
  }

  @override
  void didUpdateWidget(_SharePanel oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.table.id == _base.id && widget.table.revision > _base.revision) {
      _base = widget.table;
    }
  }

  Future<void> _loadGrants({bool markLoading = true}) async {
    if (!_alive()) return;
    final run = ++_grantsRun;
    if (markLoading) {
      setState(() {
        _grantsLoading = true;
        _grantsProblem = null;
        _stale = false;
      });
    }
    try {
      final page = await widget.api.listTableMembers(id: _localId(_base.id));
      if (!_active(run)) return;
      setState(() {
        _grants = page.items;
        _grantsProblem = null;
        _stale = false;
        _dropPickedIfNotCandidate(page.items);
      });
    } on StubeProblem catch (e) {
      if (!_active(run)) return;
      if (_isDenied(e)) {
        widget.onLost(e);
        return;
      }
      setState(() {
        _grants = null;
        _grantsProblem = _serverShareError(e);
      });
    } on Object {
      if (!_active(run)) return;
      setState(() {
        _grants = null;
        _grantsProblem = _localShareError(_ShareErrorKind.couldNotLoadSharing);
      });
    } finally {
      if (_active(run)) setState(() => _grantsLoading = false);
    }
  }

  Future<void> _loadRoster({bool markLoading = true}) async {
    if (!_alive()) return;
    final run = ++_rosterRun;
    if (markLoading) {
      setState(() {
        _rosterLoading = true;
        _rosterProblem = null;
      });
    }
    try {
      final page = await CoreApi(widget.client).listHouseholdMembers();
      if (!_alive() || run != _rosterRun) return;
      setState(() {
        _roster = page.items;
        _rosterProblem = null;
        if (_grants case final grants?) _dropPickedIfNotCandidate(grants);
      });
    } on StubeProblem catch (e) {
      if (!_alive() || run != _rosterRun) return;
      setState(() {
        _roster = null;
        _rosterProblem = _serverShareError(e);
      });
    } on Object {
      if (!_alive() || run != _rosterRun) return;
      setState(() {
        _roster = null;
        _rosterProblem = _localShareError(_ShareErrorKind.couldNotLoadMembers);
      });
    } finally {
      if (_alive() && run == _rosterRun) {
        setState(() => _rosterLoading = false);
      }
    }
  }

  Future<bool> _refreshAuthorized() async {
    final run = ++_grantsRun;
    try {
      final detail = await widget.api.getTable(id: _localId(_base.id));
      if (!_active(run)) return true;
      if (detail.role != TableRole.owner) {
        _base = detail;
        _grants = null;
        widget.onUpdated(detail);
        return true;
      }
      _base = detail;
      final page = await widget.api.listTableMembers(id: _localId(detail.id));
      if (!_active(run)) return true;
      setState(() {
        _grants = page.items;
        _grantsProblem = null;
        _stale = false;
        _failed = null;
        _grantsLoading = false;
        _dropPickedIfNotCandidate(page.items);
      });
      widget.onUpdated(detail);
      return true;
    } on StubeProblem catch (e) {
      if (!_active(run)) return true;
      if (_isDenied(e)) {
        widget.onLost(e);
        return false;
      }
      _keepUnread();
      return false;
    } on Object {
      if (!_active(run)) return true;
      _keepUnread();
      return false;
    }
  }

  /// The list stays as last read, with changes off until a read works.
  void _keepUnread() => setState(() {
    _stale = true;
    _grantsLoading = false;
    _failed = null;
  });

  Future<void> _reload() async {
    if (_busy || !_alive()) return;
    setState(() => _busy = true);
    await _refreshAuthorized();
    if (_alive()) setState(() => _busy = false);
  }

  Future<void> _mutate(String account, TableGrantRole? role) async {
    if (_busy || !_alive()) return;
    setState(() {
      _busy = true;
      _failed = null;
    });
    final id = _localId(_base.id);
    final ifMatch = '"${_base.revision}"';
    try {
      final updated = role == null
          ? await widget.api.revokeTable(
              id: id,
              account: account,
              ifMatch: ifMatch,
            )
          : await widget.api.shareTable(
              id: id,
              account: account,
              ifMatch: ifMatch,
              body: TableGrant(role: role),
            );
      if (!_alive()) return;
      setState(() {
        _base = updated;
        // The server confirmed it, so the list says it even if reading it again fails.
        if (_grants case final grants?) {
          _grants = _changed(grants, account, role);
        }
        _picked = null;
        _role = TableGrantRole.reader;
      });
      widget.onUpdated(updated);
      final confirmed = await _refreshAuthorized();
      if (confirmed && _alive()) widget.onClose();
    } on StubeProblem catch (e) {
      if (!_alive()) return;
      if (_isDenied(e)) {
        widget.onLost(e);
        return;
      }
      if (e.status == 412) {
        final ok = await _refreshAuthorized();
        if (ok && _alive()) {
          setState(
            () => _failed = _localShareError(_ShareErrorKind.sharingChanged),
          );
        }
        return;
      }
      setState(() => _failed = _serverShareError(e));
    } on Object {
      if (!_alive()) return;
      setState(() => _failed = _localShareError(_ShareErrorKind.sharingFailed));
    } finally {
      if (_alive()) setState(() => _busy = false);
    }
  }

  /// [grants] with [account] holding [role], or no longer listed without one.
  List<TableMember> _changed(
    List<TableMember> grants,
    String account,
    TableGrantRole? role,
  ) {
    final held = grants.any((grant) => grant.accountId == account);
    return [
      for (final grant in grants)
        if (grant.accountId != account)
          grant
        else if (role != null)
          TableMember(accountId: account, role: role),
      if (!held && role != null) TableMember(accountId: account, role: role),
    ];
  }

  String _labelOf(HouseholdMember member, List<HouseholdMember> roster) {
    final duplicate = roster.any(
      (other) =>
          other.id != member.id && other.displayName == member.displayName,
    );
    return duplicate
        ? '${member.displayName} (${member.username})'
        : member.displayName;
  }

  String _nameOf(String account) {
    final roster = _roster;
    final member = roster?.where((one) => one.id == account).firstOrNull;
    return member == null || roster == null
        ? account
        : _labelOf(member, roster);
  }

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final theme = Theme.of(context);
    final copy = _copy;
    final grants = _grants;
    final grantsProblem = _grantsProblem == null
        ? null
        : _shareErrorText(copy, _grantsProblem!);
    final failed = _failed == null ? null : _shareErrorText(copy, _failed!);
    return AlertDialog(
      scrollable: true,
      title: _DialogTitle(copy.shareTitle(_base.title)),
      content: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Text(copy.shareDescription, style: theme.textTheme.bodySmall),
          SizedBox(height: tokens.space3),
          if (_grantsLoading && grants == null)
            Center(child: StubeLoading(label: copy.loadingSharing))
          else if (grantsProblem != null && grants == null) ...[
            Semantics(
              liveRegion: true,
              child: StubeMessageBlock.error(message: grantsProblem),
            ),
            SizedBox(height: tokens.space2),
            Wrap(
              spacing: tokens.space2,
              runSpacing: tokens.space2,
              children: [
                TextButton(
                  onPressed: _busy ? null : () => unawaited(_loadGrants()),
                  child: Text(copy.tryAgain),
                ),
              ],
            ),
          ] else ...[
            if (_stale) ...[
              StubeStaleNotice(onRetry: () => unawaited(_reload())),
              SizedBox(height: tokens.space2),
            ],
            if ((grants ?? const <TableMember>[]).isEmpty) ...[
              // An old empty list does not say that nobody has access.
              if (!_stale)
                Text(copy.onlyYouShare, style: theme.textTheme.bodyMedium),
            ] else ...[
              Text(copy.peopleWithAccess, style: theme.textTheme.labelLarge),
              SizedBox(height: tokens.space1),
              for (final grant in grants!) _grantRow(context, copy, grant),
            ],
            SizedBox(height: tokens.space3),
            // Who can be added is only known from a list that was just read.
            if (!_stale || _picked != null)
              _rosterSection(context, copy, grants ?? const <TableMember>[]),
            if (failed != null) ...[
              SizedBox(height: tokens.space3),
              Semantics(
                liveRegion: true,
                child: StubeMessageBlock.error(message: failed),
              ),
            ],
          ],
        ],
      ),
      actions: [TextButton(onPressed: widget.onClose, child: Text(copy.close))],
    );
  }

  Widget _grantRow(BuildContext context, _TablesCopy copy, TableMember grant) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final theme = Theme.of(context);
    final name = _nameOf(grant.accountId);
    return Padding(
      padding: EdgeInsets.only(bottom: tokens.space2),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(name, style: theme.textTheme.bodyMedium),
          SizedBox(height: tokens.space1),
          Wrap(
            spacing: tokens.space2,
            runSpacing: tokens.space2,
            crossAxisAlignment: WrapCrossAlignment.center,
            children: [
              for (final role in TableGrantRole.values)
                ChoiceChip(
                  label: ChipLabel(copy.role(role.wire)),
                  selected: grant.role == role,
                  onSelected: _busy || _stale
                      ? null
                      : (_) {
                          if (grant.role != role) {
                            unawaited(_mutate(grant.accountId, role));
                          }
                        },
                ),
              IconButton(
                tooltip: copy.removeAccess(name),
                icon: const StubeIcon('close'),
                onPressed: _busy || _stale
                    ? null
                    : () => unawaited(_mutate(grant.accountId, null)),
              ),
            ],
          ),
        ],
      ),
    );
  }

  Widget _rosterSection(
    BuildContext context,
    _TablesCopy copy,
    List<TableMember> grants,
  ) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final theme = Theme.of(context);
    final roster = _roster;
    final rosterProblem = _rosterProblem == null
        ? null
        : _shareErrorText(copy, _rosterProblem!);
    if (_rosterLoading && roster == null) {
      return Center(child: StubeLoading(label: copy.loadingMembers));
    }
    if (rosterProblem != null && roster == null) {
      return Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Semantics(
            liveRegion: true,
            child: StubeMessageBlock.error(message: rosterProblem),
          ),
          SizedBox(height: tokens.space2),
          TextButton(
            onPressed: _busy ? null : () => unawaited(_loadRoster()),
            child: Text(copy.reloadMembers),
          ),
        ],
      );
    }
    if (roster == null) return const SizedBox.shrink();
    final granted = {for (final grant in grants) grant.accountId};
    final others = [
      for (final member in roster)
        if (member.id != widget.accountId) member,
    ];
    final candidates = [
      for (final member in others)
        if (!granted.contains(member.id)) member,
    ];
    if (candidates.isEmpty) {
      return Text(
        others.isEmpty ? copy.noOneElse : copy.everyoneHasAccess,
        style: theme.textTheme.bodySmall,
      );
    }
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(copy.shareWith, style: theme.textTheme.labelLarge),
        SizedBox(height: tokens.space1),
        Wrap(
          spacing: tokens.space2,
          runSpacing: tokens.space2,
          children: [
            // While the list is stale, only who was picked stays.
            for (final member in candidates)
              if (!_stale || _picked == member.id)
                ChoiceChip(
                  label: ChipLabel(_labelOf(member, roster)),
                  selected: _picked == member.id,
                  onSelected: _busy || _stale
                      ? null
                      : (_) => setState(() {
                          _picked = _picked == member.id ? null : member.id;
                        }),
                ),
          ],
        ),
        SizedBox(height: tokens.space2),
        Wrap(
          spacing: tokens.space2,
          runSpacing: tokens.space2,
          children: [
            for (final role in TableGrantRole.values)
              ChoiceChip(
                label: ChipLabel(copy.role(role.wire)),
                selected: _role == role,
                onSelected: _busy || _stale
                    ? null
                    : (_) => setState(() => _role = role),
              ),
          ],
        ),
        SizedBox(height: tokens.space2),
        Wrap(
          spacing: tokens.space2,
          runSpacing: tokens.space2,
          children: [
            FilledButton(
              onPressed: _busy || _stale || _picked == null
                  ? null
                  : () => unawaited(_mutate(_picked!, _role)),
              child: Text(copy.share),
            ),
          ],
        ),
      ],
    );
  }
}
