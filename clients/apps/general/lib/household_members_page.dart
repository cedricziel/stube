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
      if (mounted) _link = link;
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
        onPressed: () => unawaited(_load()),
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
    });
    try {
      final members = await widget.client.listMembers();
      if (mounted) _members = members;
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
                      ],
                    ),
              actions: _actions(),
            ),
    );
  }
}
