import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'share_address_button.dart';

/// The roster of the household selected in Settings.
class HouseholdMembersPage extends StatefulWidget {
  /// Creates the roster for [household].
  const HouseholdMembersPage({
    required this.household,
    required this.client,
    super.key,
  });

  /// The membership the shell opened.
  final MyHousehold household;

  /// Bound to that household's session.
  final HouseholdMembersClient client;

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

  void _select(PendingInvitation? invitation) => setState(() {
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
            onPressed: _confirming || _revokeBusy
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
        else ...[
          Text(
            'Revoke the ${_roleName(invitation.role)} invitation that '
            'expires ${_expiry(invitation)}? Its link stops working.',
          ),
          if (_revokeFailure case final message?)
            StubeMessageBlock.error(message: message),
          if (_revokeBusy)
            const StubeLoading(label: 'Revoking invitation')
          else ...[
            TextButton(
              onPressed: () => _select(null),
              style: touchTarget(),
              child: const Text('Cancel'),
            ),
            FilledButton(
              onPressed: () => unawaited(_revoke(invitation)),
              style: touchTarget(),
              child: Text(
                _revokeFailure == null ? 'Revoke invitation' : 'Retry revoke',
              ),
            ),
          ],
        ],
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
            if (!_loading) setState(() => _confirming = true);
          },
          child: const Text('Invite a member'),
        ),
      TextButton(
        onPressed: () {
          _revokeNotice = null;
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
    if (_loading || _confirming) return;
    setState(() {
      _loading = true;
      _members = null;
      _error = null;
      _pending = null;
      _pendingError = null;
      _revoking = null;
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
              body: members == null
                  ? StubeMessageBlock.error(message: _error!)
                  : Column(
                      crossAxisAlignment: CrossAxisAlignment.stretch,
                      children: [
                        Text(
                          widget.household.name,
                          style: Theme.of(context).textTheme.titleLarge,
                        ),
                        const Text(
                          'These roles apply to this household only. Server administration is separate.',
                        ),
                        for (final member in members)
                          StubeValueTile(
                            title: member.displayName,
                            value: '@${member.username} · ${_role(member)}',
                          ),
                        if (_manages) ..._invitations(),
                      ],
                    ),
              actions: _actions(),
            ),
    );
  }
}
