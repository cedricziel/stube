import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'share_address_button.dart';
import 'step_up_message.dart';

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

  static const _denied = 'Access denied. Check your household role.';

  bool get _manages => const {'owner', 'admin'}.contains(widget.household.role);

  Future<void> _loadPending() async {
    if (!_manages) return;
    try {
      final pending = await widget.client.listInvitations();
      if (!mounted) return;
      setState(() {
        _pending = pending;
        _pendingError = null;
      });
    } on Object catch (error) {
      if (!mounted) return;
      setState(() {
        _pending = null;
        _revoking = null;
        _pendingError = switch (error) {
          StubeProblem(status: 403) => _denied,
          _ => 'Could not load invitations.',
        };
      });
    }
  }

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

  String get _onlyOwner =>
      'You are the only owner of ${widget.household.name}, so you cannot leave '
      'it. To leave, first make someone else an owner in web Admin.';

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
    final gone = self
        ? 'You are no longer a member of $house.'
        : '$name is no longer a member of $house.';
    String notice;
    var left = false;
    try {
      // The confirmation names what was true when it opened, so look again.
      final members = await widget.client.listMembers();
      final current = members.where((m) => m.id == member.id).firstOrNull;
      if (current == null) {
        notice = gone;
      } else if (current.role != member.role) {
        notice = self
            ? 'Your role changed, so you are still a member. Check it and try '
                  'again.'
            : "$name's role changed, so nothing was removed. Check it and try "
                  'again.';
      } else if (self && !_mayLeave(members)) {
        notice = _onlyOwner;
      } else if (!self && !_mayRemove(members, current)) {
        notice = _denied;
      } else {
        await widget.client.removeMember(
          member.id,
          household: widget.household.id,
        );
        left = self;
        notice = self
            ? 'You left $house. Sign in again to continue.'
            : '$name was removed from $house.';
      }
    } on Object catch (error) {
      if (!mounted) return;
      switch (error) {
        case StubeProblem(status: 404):
          notice = gone;
        case StubeProblem(status: 403):
          notice = _denied;
        case StubeProblem(status: 409) when self:
          notice = _onlyOwner;
        default:
          setState(() {
            _removeBusy = false;
            _removeFailure = self
                ? 'No confirmation received. Retry to check your membership.'
                : 'No confirmation received. Retry to check $name.';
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
    if (current == null) return '$name is no longer a member of $house.';
    if (current.role != member.role) {
      return "$name's role changed, so this request was not sent. Check it "
          'and try again.';
    }
    if (!_maySignOut(members, current)) return _denied;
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
    return '$name was signed out of $house on all devices.';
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
      failure = stepUpMessage(stop.problem, household: widget.household.name);
    } on StubeProblem catch (problem) {
      switch (problem) {
        case StubeProblem(status: 403):
          notice = _denied;
        case StubeProblem(status: 404):
          failure = 'The server could not find this member.';
        case StubeProblem(type: stepUpRequired):
          failure = 'The server still asks for a newer sign-in.';
        default:
          failure = 'The server did not confirm this.';
      }
    } on Object {
      failure = 'The server did not confirm this.';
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
            ? '$notice An earlier request may have signed $name out.'
            : notice;
      } else {
        _removeFailure = unconfirmed
            ? '$failure $name may still be signed in. Retry to make sure.'
            : '$failure $name was not signed out.';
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
        child: const Text('Cancel'),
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
    final you = self ? ' (you)' : '';
    final VoidCallback? choose = _confirming || _removeBusy || _revokeBusy
        ? null
        : () => _selectMember(member);
    return [
      StubeValueTile(
        title: name,
        value: '@${member.username} · ${_role(member)}$you',
      ),
      if (_removing?.id == member.id && _signOut) ...[
        Semantics(header: true, child: Text('Sign $name out of all devices?')),
        ..._confirmation(
          question:
              'Browsers, apps and connected devices such as phone backup lose '
              'access to $house until $name signs in again. $name stays a '
              'member and nothing is deleted. Other households are not '
              'affected. You may have to sign in again yourself first.',
          choice: CheckboxListTile(
            contentPadding: EdgeInsets.zero,
            controlAffinity: ListTileControlAffinity.leading,
            title: Text(
              'Also revoke app passwords and access tokens for $house',
            ),
            subtitle: const Text('Otherwise they keep working.'),
            value: _revokeApps,
            onChanged: _removeBusy
                ? null
                : (value) => setState(() => _revokeApps = value ?? false),
          ),
          failure: _removeFailure,
          busy: _removeBusy,
          busyLabel: _signingIn ? 'Waiting for your sign-in' : 'Signing out',
          action: _removeFailure == null ? 'Sign out' : 'Retry sign-out',
          onCancel: () => _selectMember(null),
          onConfirm: () => unawaited(_signOutMember(_removing!)),
        ),
      ] else if (_removing?.id == member.id) ...[
        Semantics(
          header: true,
          child: Text(self ? 'Leave $house?' : 'Remove $name from $house?'),
        ),
        ..._confirmation(
          question: self
              ? 'You lose access to $house at once, and your app passwords '
                    'and access tokens for it are deleted. Your own files '
                    'and photos stay on the server, where other members '
                    'cannot open them. Unless you join again, your private '
                    'calendar, calendars that only you can see, your private '
                    'contacts and your private task list are deleted after 30 '
                    'days. Calendars that you share stay for the people who can '
                    'see them. '
                    'What you shared with others stays shared. Stube Hub '
                    'signs you out; sign in again to use another household.'
              : '$name loses access to $house at once, and their app '
                    'passwords and access tokens for it are deleted. Their '
                    'own files and photos stay on the server, where other '
                    'members cannot open them. Unless they join again, their '
                    'private calendar, any calendars that only they can see, '
                    'their private contacts and their private task list are '
                    'deleted after 30 days. Any calendars that they share stay '
                    'for the people who can see them. '
                    'What they shared with others stays shared.',
          failure: _removeFailure,
          busy: _removeBusy,
          busyLabel: self ? 'Leaving household' : 'Removing member',
          action: switch ((self, _removeFailure != null)) {
            (true, false) => 'Leave household',
            (true, true) => 'Retry leaving',
            (false, false) => 'Remove member',
            (false, true) => 'Retry removal',
          },
          onCancel: () => _selectMember(null),
          onConfirm: () => unawaited(_remove(_removing!)),
        ),
      ] else if (self && _mayLeave(members))
        TextButton(
          onPressed: choose,
          style: touchTarget(),
          child: const Text('Leave household'),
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
            child: Text(
              'Sign out of all devices',
              semanticsLabel: 'Sign $name out of all devices',
            ),
          ),
        TextButton(
          onPressed: choose,
          style: touchTarget(),
          child: Text('Remove', semanticsLabel: 'Remove $name'),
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
    const gone =
        'This invitation is no longer pending. It may have been used, revoked '
        'or expired. Check the member list.';
    String notice;
    try {
      // Revoking also succeeds for a used invitation, so look first.
      final current = await widget.client.listInvitations();
      if (current.any((row) => row.id == invitation.id)) {
        await widget.client.revokeInvitation(invitation.id);
        notice = 'Invitation revoked.';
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
            _pendingError = _denied;
          });
          return;
        default:
          setState(() {
            _revokeBusy = false;
            _revokeFailure =
                'No confirmation received. Retry to check this invitation.';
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
          'Pending invitations',
          style: Theme.of(context).textTheme.titleMedium,
        ),
      ),
      if (_revokeNotice case final notice?)
        Semantics(liveRegion: true, child: Text(notice)),
      if (_pendingError case final message?)
        StubeMessageBlock.error(message: message)
      else if (pending != null && pending.isEmpty)
        const Text('No pending invitations.'),
      for (final invitation in pending ?? const <PendingInvitation>[]) ...[
        StubeValueTile(
          title: _roleName(invitation.role),
          value:
              'Expires ${_expiry(invitation)} · '
              'used ${invitation.uses} of ${invitation.maxUses}',
        ),
        if (_revoking?.id != invitation.id)
          TextButton(
            // An open invite flow may be showing the link this would end.
            onPressed: _confirming || _revokeBusy || _removeBusy
                ? null
                : () => _select(invitation),
            style: touchTarget(),
            child: Text(
              'Revoke',
              semanticsLabel:
                  'Revoke ${_roleName(invitation.role)} invitation, '
                  'expires ${_expiry(invitation)}',
            ),
          )
        else
          ..._confirmation(
            question:
                'Revoke the ${_roleName(invitation.role)} invitation that '
                'expires ${_expiry(invitation)}? Its link stops working.',
            failure: _revokeFailure,
            busy: _revokeBusy,
            busyLabel: 'Revoking invitation',
            action: _revokeFailure == null
                ? 'Revoke invitation'
                : 'Retry revoke',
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
        StubeProblem(status: 403) =>
          'Access denied. Check your household role.',
        FormatException() => 'Could not verify the invitation link.',
        _ => 'No confirmation received. Retry to recover the same invitation.',
      };
    } finally {
      if (mounted) setState(() => _creating = false);
    }
  }

  List<Widget> _actions() {
    if (_left) return const [];
    if (_creating) return [const StubeLoading(label: 'Creating invitation')];
    if (_link case final link?) {
      return [
        const Text(
          'Share this one-use link privately. It stays valid for seven days unless used or revoked.',
        ),
        shareAddressButton(
          link,
          appName: 'invitation',
          key: const ValueKey('share-invitation'),
        ),
        ?shareError(link),
        TextButton(onPressed: _dismiss, child: const Text('Done')),
      ];
    }
    if (_attempt?.expired == true) {
      return [
        const Text(
          'Too late to retry safely. The first invitation may still be valid.',
        ),
        TextButton(onPressed: _dismiss, child: const Text('Done')),
      ];
    }
    if (_confirming) {
      return [
        Text('Invite a member to ${widget.household.name}?'),
        const Text(
          'Anyone with the link can join once as a member within seven days.',
        ),
        if (_failure case final message?)
          StubeMessageBlock.error(message: message),
        TextButton(onPressed: _dismiss, child: const Text('Cancel')),
        FilledButton(
          onPressed: () => unawaited(_create()),
          child: Text(
            _attempt == null ? 'Create invitation' : 'Retry invitation',
          ),
        ),
      ];
    }
    return [
      if (_members != null &&
          const {'owner', 'admin'}.contains(widget.household.role))
        FilledButton(
          onPressed: () {
            if (_loading || _removeBusy) return;
            // The roster is not read again while an invitation is open.
            setState(() {
              _removing = null;
              _confirming = true;
            });
          },
          child: const Text('Invite a member'),
        ),
      TextButton(
        onPressed: () {
          _revokeNotice = null;
          _memberNotice = null;
          unawaited(_load());
        },
        child: const Text('Reload'),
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
      _members = null;
      _error = null;
      _pending = null;
      _pendingError = null;
      _revoking = null;
      _removing = null;
    });
    try {
      final members = await widget.client.listMembers();
      if (!mounted) return;
      _members = members;
      await _loadPending();
    } on Object catch (error) {
      if (!mounted) return;
      _error = switch (error) {
        StubeProblem(status: 403) => 'Access denied. Check your household.',
        _ => 'Could not load household members.',
      };
    } finally {
      if (mounted) setState(() => _loading = false);
    }
  }

  String _roleName(String role) => switch (role) {
    'owner' => 'Owner',
    'admin' => 'Admin',
    'member' => 'Member',
    'guest' => 'Guest',
    _ => role,
  };

  String _role(HouseholdMember member) => switch (member.role) {
    'admin' => 'Household admin',
    'owner' => 'Household owner',
    'member' => 'Member',
    'guest' => 'Guest',
    _ => member.role,
  };

  @override
  Widget build(BuildContext context) {
    final members = _members;
    return Scaffold(
      appBar: AppBar(title: const Text('Household members')),
      body: _loading
          ? const StubeLoading(label: 'Loading members')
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
                    Text(
                      widget.household.name,
                      style: Theme.of(context).textTheme.titleLarge,
                    ),
                    const Text(
                      'These roles apply to this household only. Server administration is separate.',
                    ),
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
