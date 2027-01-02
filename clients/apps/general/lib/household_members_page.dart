import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'share_address_button.dart';
import 'texts/hub_texts.dart';
import 'texts/members_texts.dart';

/// The roster of the household selected in Settings.
class HouseholdMembersPage extends StatefulWidget {
  /// Creates the roster for [household].
  const HouseholdMembersPage({
    required this.household,
    required this.client,
    required this.onLeft,
    this.stepUp,
    super.key,
  });

  /// The membership the shell opened.
  final MyHousehold household;

  /// Bound to that household's session.
  final HouseholdMembersClient client;

  /// Runs once the server confirms this account left; its sign-in here is over by then.
  final Future<void> Function() onLeft;

  /// Asks for a fresh sign-in; signing a member out is not offered when null.
  final StepUp? stepUp;

  @override
  State<HouseholdMembersPage> createState() => _HouseholdMembersPageState();
}

class _HouseholdMembersPageState extends State<HouseholdMembersPage>
    with AddressSharing {
  List<HouseholdMember>? _members;
  String? _error;
  bool _loading = false;

  // Kept from an earlier read, because the latest one has not worked.
  bool _stale = false;
  bool _pendingStale = false;

  MemberInvitation? _attempt;
  bool _confirming = false;
  bool _creating = false;
  String? _link;
  String? _failure;

  List<PendingInvitation>? _pending;
  String? _pendingError;
  PendingInvitation? _revoking;
  bool _revokeBusy = false;
  String? _revokeNotice;
  String? _revokeFailure;

  HouseholdMember? _removing;
  bool _removeBusy = false;
  String? _memberNotice;
  String? _removeFailure;
  bool _left = false;

  // The chosen member's action is signing out, not removal.
  bool _signOut = false;
  bool _revokeApps = false;
  bool _signingIn = false;

  // Members whose sign-out was sent without a reply. Only a confirmed one settles it.
  final _unconfirmed = <String>{};

  // Kept, so an answer that arrives after the page closed can still be worded.
  late MembersTexts _says;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _says = HubTexts.ofScreen(context).members;
  }

  bool get _manages => const {'owner', 'admin'}.contains(widget.household.role);

  Future<void> _loadPending() async {
    if (!_manages) return;
    try {
      final pending = await widget.client.listInvitations();
      if (!mounted) return;
      setState(() {
        _pending = pending;
        _pendingError = null;
        _pendingStale = false;
      });
    } on Object catch (error) {
      if (!mounted) return;
      setState(() {
        _revoking = null;
        if (_pending != null && !_gone(error)) {
          _pendingStale = true;
          return;
        }
        _pending = null;
        _pendingStale = false;
        _pendingError = switch (error) {
          StubeProblem(status: 403) => _says.deniedRole,
          _ => _says.invitationsNotLoaded,
        };
      });
    }
  }

  // The server no longer shows it to this person, so neither does the page.
  static bool _gone(Object error) =>
      error is StubeProblem && (error.status == 403 || error.status == 404);

  // Nothing is changed on the strength of a list that may be old.
  bool get _current => !_loading && !_stale;

  String get _me => widget.client.session.record.accountId;

  // Read the own role from the roster: it can change while this page is open.
  bool _mayRemove(List<HouseholdMember> members, HouseholdMember target) {
    if (target.id == _me) return false;
    return switch (members.where((m) => m.id == _me).firstOrNull?.role) {
      'owner' => true,
      'admin' => target.role == 'member' || target.role == 'guest',
      _ => false,
    };
  }

  // A household keeps one person who owns it.
  bool _mayLeave(List<HouseholdMember> members) {
    final role = members.where((m) => m.id == _me).firstOrNull?.role;
    return role != null &&
        (role != 'owner' ||
            members.any(
              (m) => m.id != _me && m.role == 'owner' && m.kind != 'service',
            ));
  }

  String get _onlyOwner => _says.onlyOwner(widget.household.name);

  // A service account never signs in, so it could not come back.
  bool _maySignOut(List<HouseholdMember> members, HouseholdMember target) =>
      widget.stepUp != null &&
      target.kind != 'service' &&
      _mayRemove(members, target);

  void _selectMember(HouseholdMember? member, {bool signOut = false}) =>
      setState(() {
        _removing = member;
        _signOut = signOut;
        _revokeApps = false;
        _revoking = null;
        _memberNotice = null;
        _removeFailure = null;
      });

  Future<void> _remove(HouseholdMember member) async {
    if (_removeBusy) return;
    setState(() {
      _removeBusy = true;
      _removeFailure = null;
    });
    final name = member.displayName;
    final house = widget.household.name;
    final self = member.id == _me;
    final gone = _says.gone(name, house, self: self);
    String notice;
    var left = false;
    try {
      // The confirmation names what was true when it opened, so look again.
      final members = await widget.client.listMembers();
      final current = members.where((m) => m.id == member.id).firstOrNull;
      if (current == null) {
        notice = gone;
      } else if (current.role != member.role) {
        notice = _says.roleChanged(name, self: self);
      } else if (self && !_mayLeave(members)) {
        notice = _onlyOwner;
      } else if (!self && !_mayRemove(members, current)) {
        notice = _says.deniedRole;
      } else {
        await widget.client.removeMember(
          member.id,
          household: widget.household.id,
        );
        left = self;
        notice = _says.removed(name, house, self: self);
        _members = [...?_members?.where((m) => m.id != member.id)];
      }
    } on Object catch (error) {
      if (!mounted) return;
      switch (error) {
        case StubeProblem(status: 404):
          notice = gone;
        case StubeProblem(status: 403):
          notice = _says.deniedRole;
        case StubeProblem(status: 409) when self:
          notice = _onlyOwner;
        default:
          setState(() {
            _removeBusy = false;
            _removeFailure = _says.removalUnconfirmed(name, self: self);
          });
          return;
      }
    }
    if (!mounted) return;
    setState(() {
      _removeBusy = false;
      _removing = null;
      _memberNotice = notice;
      _left = left;
    });
    await (left ? widget.onLeft() : _load());
  }

  /// One try with [client]'s sign-in. The confirmation, and a sign-in after it, take time, so it
  /// reads the list again first.
  Future<String> _trySignOut(
    HouseholdMembersClient client,
    HouseholdMember member,
  ) async {
    final name = member.displayName;
    final house = widget.household.name;
    final members = await client.listMembers();
    final current = members.where((m) => m.id == member.id).firstOrNull;
    if (current == null) return _says.gone(name, house, self: false);
    if (current.role != member.role) {
      return _says.signOutNotSent(name);
    }
    if (!_maySignOut(members, current)) return _says.deniedRole;
    try {
      await client.signOutMember(
        member.id,
        household: widget.household.id,
        revokeAppCredentials: _revokeApps,
      );
    } on Object catch (error) {
      // An unanswered request is sent twice, so a later failure can follow a success. Only these refusals prove that nothing happened.
      if (error is! StubeProblem ||
          !const {401, 403, 404}.contains(error.status)) {
        _unconfirmed.add(member.id);
      }
      rethrow;
    }
    _unconfirmed.remove(member.id);
    return _says.signedOut(name, house);
  }

  Future<String> _signOutWithFreshSignIn(HouseholdMember member) {
    if (!mounted) throw const StepUpStopped(StepUpProblem.abandoned);
    setState(() => _signingIn = true);
    final client = widget.client;
    final home = widget.household.id;
    return widget.stepUp!.run(
      household: home,
      isCurrent: () =>
          mounted &&
          client.isCurrent() &&
          client.session.tokens.household == home,
      action: (token) {
        setState(() => _signingIn = false);
        return _trySignOut(client.steppedUp(token), member);
      },
    );
  }

  Future<void> _signOutMember(HouseholdMember member) async {
    if (_removeBusy) return;
    setState(() {
      _removeBusy = true;
      _removeFailure = null;
    });
    String? notice;
    String? failure;
    try {
      try {
        notice = await _trySignOut(widget.client, member);
      } on StubeProblem catch (problem) {
        if (problem.type != stepUpRequired) rethrow;
        notice = await _signOutWithFreshSignIn(member);
      }
    } on StepUpStopped catch (stop) {
      failure = _says.stepUp(stop.problem, house: widget.household.name);
    } on StubeProblem catch (problem) {
      switch (problem) {
        case StubeProblem(status: 403):
          notice = _says.deniedRole;
        case StubeProblem(status: 404):
          failure = _says.memberNotFound;
        case StubeProblem(type: stepUpRequired):
          failure = _says.stillAsksForSignIn;
        default:
          failure = _says.notConfirmed;
      }
    } on Object {
      failure = _says.notConfirmed;
    }
    if (!mounted) return;
    final name = member.displayName;
    final unconfirmed = _unconfirmed.contains(member.id);
    setState(() {
      _removeBusy = false;
      _signingIn = false;
      if (failure == null) {
        _removing = null;
        _memberNotice = unconfirmed
            ? '$notice ${_says.mayBeSignedOut(name)}'
            : notice;
      } else {
        _removeFailure = unconfirmed
            ? '$failure ${_says.mayBeSignedIn(name)}'
            : '$failure ${_says.notSignedOut(name)}';
      }
    });
    if (failure == null) await _load();
  }

  /// The step between choosing a destructive action and doing it.
  List<Widget> _confirmation({
    required String question,
    required String? failure,
    required bool busy,
    required String busyLabel,
    required String action,
    required VoidCallback onCancel,
    required VoidCallback onConfirm,
    Widget? choice,
  }) => [
    Text(question),
    ?choice,
    if (failure != null) StubeMessageBlock.error(message: failure),
    if (busy)
      StubeLoading(label: busyLabel)
    else ...[
      TextButton(
        onPressed: onCancel,
        style: touchTarget(),
        child: Text(_says.cancel),
      ),
      FilledButton(
        onPressed: onConfirm,
        style: touchTarget(),
        child: Text(action),
      ),
    ],
  ];

  List<Widget> _member(List<HouseholdMember> members, HouseholdMember member) {
    final name = member.displayName;
    final house = widget.household.name;
    final self = member.id == _me;
    final VoidCallback? choose =
        !_current || _confirming || _removeBusy || _revokeBusy
        ? null
        : () => _selectMember(member);
    return [
      StubeValueTile(
        title: name,
        value:
            '@${member.username} · ${_says.memberRole(member.role, self: self)}',
      ),
      if (_removing?.id == member.id && _signOut) ...[
        Semantics(
          header: true,
          child: Text(
            _says.signOutQuestion(name),
            style: Theme.of(context).textTheme.bodyStrong,
          ),
        ),
        ..._confirmation(
          question: _says.signOutEffect(name, house),
          choice: CheckboxListTile(
            contentPadding: EdgeInsets.zero,
            controlAffinity: ListTileControlAffinity.leading,
            title: Text(_says.revokeToo(house)),
            subtitle: Text(_says.otherwiseKept),
            value: _revokeApps,
            onChanged: _removeBusy
                ? null
                : (value) => setState(() => _revokeApps = value ?? false),
          ),
          failure: _removeFailure,
          busy: _removeBusy,
          busyLabel: _signingIn ? _says.waitingForSignIn : _says.signingOut,
          action: _says.confirmSignOut(again: _removeFailure != null),
          onCancel: () => _selectMember(null),
          onConfirm: () => unawaited(_signOutMember(_removing!)),
        ),
      ] else if (_removing?.id == member.id) ...[
        Semantics(
          header: true,
          child: Text(
            _says.removeQuestion(name, house, self: self),
            style: Theme.of(context).textTheme.bodyStrong,
          ),
        ),
        ..._confirmation(
          question: _says.removeEffect(name, house, self: self),
          failure: _removeFailure,
          busy: _removeBusy,
          busyLabel: _says.removing(self: self),
          action: _says.confirmRemoval(
            self: self,
            again: _removeFailure != null,
          ),
          onCancel: () => _selectMember(null),
          onConfirm: () => unawaited(_remove(_removing!)),
        ),
      ] else if (self && _mayLeave(members))
        TextButton(
          onPressed: choose,
          style: touchTarget(),
          child: Text(_says.confirmRemoval(self: true, again: false)),
        )
      else if (self)
        Text(_onlyOwner)
      else if (_mayRemove(members, member)) ...[
        if (_maySignOut(members, member))
          TextButton(
            onPressed: choose == null
                ? null
                : () => _selectMember(member, signOut: true),
            style: touchTarget(),
            child: Text(_says.signOut(), semanticsLabel: _says.signOut(name)),
          ),
        TextButton(
          onPressed: choose,
          style: touchTarget(),
          child: Text(_says.remove(), semanticsLabel: _says.remove(name)),
        ),
      ],
    ];
  }

  void _select(PendingInvitation? invitation) => setState(() {
    _removing = null;
    _revoking = invitation;
    _revokeNotice = null;
    _revokeFailure = null;
  });

  Future<void> _revoke(PendingInvitation invitation) async {
    if (_revokeBusy) return;
    setState(() {
      _revokeBusy = true;
      _revokeFailure = null;
    });
    final gone = _says.invitationGone;
    String notice;
    try {
      // Revoking also succeeds for a used invitation, so look first.
      final current = await widget.client.listInvitations();
      if (current.any((row) => row.id == invitation.id)) {
        await widget.client.revokeInvitation(invitation.id);
        notice = _says.revoked;
        _pending = [...?_pending?.where((row) => row.id != invitation.id)];
      } else {
        notice = gone;
      }
    } on Object catch (error) {
      if (!mounted) return;
      switch (error) {
        case StubeProblem(status: 404):
          notice = gone;
        case StubeProblem(status: 403):
          setState(() {
            _revokeBusy = false;
            _revoking = null;
            _pending = null;
            _pendingError = _says.deniedRole;
          });
          return;
        default:
          setState(() {
            _revokeBusy = false;
            _revokeFailure = _says.revokeUnconfirmed;
          });
          return;
      }
    }
    if (!mounted) return;
    setState(() {
      _revokeBusy = false;
      _revoking = null;
      _revokeNotice = notice;
    });
    await _load();
  }

  String _expiry(PendingInvitation invitation) {
    final dates = MaterialLocalizations.of(context);
    final local = invitation.expiresAt.toLocal();
    return '${dates.formatShortDate(local)} '
        '${dates.formatTimeOfDay(TimeOfDay.fromDateTime(local))}';
  }

  List<Widget> _invitations() {
    final pending = _pending;
    return [
      Semantics(
        header: true,
        child: Text(
          _says.invitations,
          style: Theme.of(context).textTheme.titleMedium,
        ),
      ),
      if (_revokeNotice case final notice?)
        Semantics(liveRegion: true, child: Text(notice)),
      if (_pendingStale && !_stale)
        StubeStaleNotice(onRetry: () => unawaited(_load())),
      if (_pendingError case final message?)
        StubeMessageBlock.error(message: message)
      else if (pending != null && pending.isEmpty)
        Text(_says.noInvitations),
      for (final invitation in pending ?? const <PendingInvitation>[]) ...[
        StubeValueTile(
          title: _says.role(invitation.role),
          value: _says.invitationState(
            _expiry(invitation),
            uses: invitation.uses,
            of: invitation.maxUses,
          ),
        ),
        if (_revoking?.id != invitation.id)
          TextButton(
            // An open invite flow may be showing the link this would end.
            onPressed:
                !_current ||
                    _pendingStale ||
                    _confirming ||
                    _revokeBusy ||
                    _removeBusy
                ? null
                : () => _select(invitation),
            style: touchTarget(),
            child: Text(
              _says.revoke,
              semanticsLabel: _says.revokeOne(
                invitation.role,
                _expiry(invitation),
              ),
            ),
          )
        else
          ..._confirmation(
            question: _says.revokeQuestion(
              invitation.role,
              _expiry(invitation),
            ),
            failure: _revokeFailure,
            busy: _revokeBusy,
            busyLabel: _says.revoking,
            action: _says.confirmRevoke(again: _revokeFailure != null),
            onCancel: () => _select(null),
            onConfirm: () => unawaited(_revoke(invitation)),
          ),
      ],
    ];
  }

  void _dismiss() {
    setState(() {
      _confirming = false;
      _attempt = null;
      clearShareError();
      _link = null;
      _failure = null;
    });
  }

  Future<void> _create() async {
    if (_creating || !_confirming || _link != null || _members == null) return;
    setState(() {
      _creating = true;
      _failure = null;
    });
    try {
      final attempt = _attempt ??= widget.client.inviteMember();
      final link = await attempt.create();
      if (!mounted) return;
      _link = link;
      unawaited(_loadPending());
    } on Object catch (error) {
      if (!mounted) return;
      _failure = switch (error) {
        StubeProblem(status: 403) => _says.deniedRole,
        FormatException() => _says.linkUnverified,
        _ => _says.inviteUnconfirmed,
      };
    } finally {
      if (mounted) setState(() => _creating = false);
    }
  }

  List<Widget> _actions() {
    if (_left) return const [];
    if (_creating) return [StubeLoading(label: _says.inviting)];
    if (_link case final link?) {
      return [
        Text(_says.shareAdvice),
        shareAddressButton(
          link,
          label: _says.shareInvitation,
          key: const ValueKey('share-invitation'),
        ),
        ?shareError(link),
        TextButton(onPressed: _dismiss, child: Text(_says.done)),
      ];
    }
    if (_attempt?.expired == true) {
      return [
        Text(_says.inviteTooLate),
        TextButton(onPressed: _dismiss, child: Text(_says.done)),
      ];
    }
    if (_confirming) {
      return [
        Text(
          _says.inviteQuestion(widget.household.name),
          style: Theme.of(context).textTheme.bodyStrong,
        ),
        Text(_says.inviteEffect),
        if (_failure case final message?)
          StubeMessageBlock.error(message: message),
        TextButton(onPressed: _dismiss, child: Text(_says.cancel)),
        FilledButton(
          onPressed: () => unawaited(_create()),
          child: Text(_says.confirmInvite(again: _attempt != null)),
        ),
      ];
    }
    return [
      if (_members != null &&
          const {'owner', 'admin'}.contains(widget.household.role))
        FilledButton(
          onPressed: !_current
              ? null
              : () {
                  if (_removeBusy) return;
                  // The roster is not read again while an invitation is open.
                  setState(() {
                    _removing = null;
                    _confirming = true;
                  });
                },
          child: Text(_says.invite),
        ),
      TextButton(
        onPressed: () {
          _revokeNotice = null;
          _memberNotice = null;
          unawaited(_load());
        },
        child: Text(_says.reload),
      ),
    ];
  }

  @override
  void initState() {
    super.initState();
    unawaited(_load());
  }

  Future<void> _load() async {
    if (_loading || _confirming || _removeBusy) return;
    setState(() {
      _loading = true;
      _error = null;
      _pendingError = null;
      _revoking = null;
      _removing = null;
    });
    try {
      final members = await widget.client.listMembers();
      if (!mounted) return;
      _members = members;
      _stale = false;
      await _loadPending();
    } on Object catch (error) {
      if (!mounted) return;
      if (_members != null && !_gone(error)) {
        _stale = true;
        return;
      }
      _members = null;
      _pending = null;
      _stale = false;
      _pendingStale = false;
      _error = switch (error) {
        StubeProblem(status: 403) => _says.deniedHousehold,
        _ => _says.notLoaded,
      };
    } finally {
      if (mounted) setState(() => _loading = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final members = _members;
    return Scaffold(
      appBar: StubeAppBar(title: _says.title),
      body: _loading && members == null
          ? StubeLoading(label: _says.loading)
          : StubeActionPage(
              body: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  if (_memberNotice case final notice?)
                    Semantics(liveRegion: true, child: Text(notice)),
                  if (_left)
                    const SizedBox.shrink()
                  else if (members == null)
                    StubeMessageBlock.error(message: _error!)
                  else ...[
                    if (_loading)
                      StubeLoading(label: _says.loading)
                    else if (_stale)
                      StubeStaleNotice(onRetry: () => unawaited(_load())),
                    Text(
                      widget.household.name,
                      style: Theme.of(context).textTheme.titleLarge,
                    ),
                    Text(_says.rolesAdvice),
                    for (final member in members) ..._member(members, member),
                    if (_manages) ..._invitations(),
                  ],
                ],
              ),
              actions: _actions(),
            ),
    );
  }
}
