import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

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

class _HouseholdMembersPageState extends State<HouseholdMembersPage> {
  List<HouseholdMember>? _members;
  String? _error;
  bool _loading = false;

  @override
  void initState() {
    super.initState();
    unawaited(_load());
  }

  Future<void> _load() async {
    if (_loading) return;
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
              actions: [
                TextButton(
                  onPressed: () => unawaited(_load()),
                  child: const Text('Reload'),
                ),
              ],
            ),
    );
  }
}
