import 'dart:async';

import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

/// Switches the signed-in account to [target]; the shell owns it because it also rebuilds what
/// the account sees (mobile-apps task 25.2c).
typedef SwitchHousehold = Future<HouseholdSwitch> Function(MyHousehold target);

/// Settings' household row: the household the account is in now, and a chooser for the others.
///
/// The households are read from the server each time Settings opens, so the name and the
/// choices are never older than that visit. With one household there is nothing to choose and
/// the row is only a name. A choice that the server refuses because the account left that
/// household says so, takes it off the list and keeps the current household. One that the
/// server opens only after a new sign-in offers that sign-in and keeps the current one too.
class HouseholdSwitcher extends StatefulWidget {
  /// Creates the row for [session]; [switchTo] runs the switch the person chose.
  const HouseholdSwitcher({
    required this.session,
    required this.httpClient,
    required this.switchTo,
    required this.openMembers,
    required this.onSignInAgain,
    required this.onAuthenticationFailure,
    this.compact = false,
    super.key,
  });

  /// The signed-in account whose households are listed.
  final AccountSession session;

  /// The client every request goes through.
  final http.Client httpClient;

  /// Switches to the chosen household.
  final SwitchHousehold switchTo;

  /// Opens the active household's roster.
  final ValueChanged<MyHousehold> openMembers;

  /// Starts sign-in again, when the token may not read the households.
  final VoidCallback onSignInAgain;

  /// Ends the session once the server confirms its sign-in was revoked.
  final Future<void> Function(AccountSession session) onAuthenticationFailure;

  /// Only the household's name, as a button when there is another to choose, for a top line.
  /// Nothing shows while the households can't be read; Settings says why.
  final bool compact;

  @override
  State<HouseholdSwitcher> createState() => _HouseholdSwitcherState();
}

class _HouseholdSwitcherState extends State<HouseholdSwitcher> {
  List<MyHousehold>? _households;
  StubeProblem? _problem;
  MyHousehold? _failedTarget;
  String? _notice;

  /// [_failedTarget] opens only after a new sign-in, so trying again is no use.
  bool _signInRequired = false;
  bool _switching = false;
  int _generation = 0;

  @override
  void initState() {
    super.initState();
    unawaited(_load());
  }

  @override
  void dispose() {
    _generation++;
    super.dispose();
  }

  void _refresh() {
    if (_switching || (_households == null && _problem == null)) return;
    setState(() {
      _households = null;
      _problem = null;
      _notice = null;
      _failedTarget = null;
    });
    unawaited(_load());
  }

  Future<void> _load({String? refusedId}) async {
    final generation = ++_generation;
    bool current() => mounted && generation == _generation;
    final client = MyHouseholdsClient(
      session: widget.session,
      httpClient: widget.httpClient,
      isCurrent: current,
      onAuthenticationFailure: widget.onAuthenticationFailure,
    );
    List<MyHousehold> found;
    try {
      found = await client.listHouseholds();
    } on StubeProblem catch (problem) {
      if (current()) setState(() => _problem = problem);
      return;
    } on Object {
      if (current()) {
        setState(
          () => _problem = const StubeProblem(
            type: 'urn:stube:problem:unavailable',
            title: "Couldn't load your households",
            status: 503,
          ),
        );
      }
      return;
    }
    if (!current()) return;
    setState(() {
      _households = found.where((item) => item.id != refusedId).toList();
      final failed = _failedTarget;
      if (failed != null) {
        final target = _choice(failed.id);
        if (_current?.id == failed.id) {
          _failedTarget = null;
          _notice = null;
        } else if (target == null) {
          _removeTarget(failed);
        } else {
          _offerRetry(target);
        }
      }
      _problem = null;
    });
  }

  bool get _mustSignInAgain {
    final problem = _problem;
    return problem != null &&
        (problem.status == 401 ||
            problem.type == 'urn:stube:problem:forbidden');
  }

  MyHousehold? get _current {
    for (final household in _households ?? const <MyHousehold>[]) {
      if (household.current) return household;
    }
    return null;
  }

  MyHousehold? _choice(String id) {
    for (final item in _households ?? const <MyHousehold>[]) {
      if (item.id == id && !item.current) return item;
    }
    return null;
  }

  Future<void> _choose() async {
    final households = _households;
    if (households == null || _switching) return;
    final target = await showStubeChoiceSheet<MyHousehold, MyHousehold>(
      context: context,
      title: 'Switch household',
      choices: households,
      labelOf: (household) => household.name,
      filterLabel: 'Filter households',
      clearTooltip: 'Clear household filter',
      emptyMessage: 'No matching households',
      row: (context, household) => ListTile(
        leading: const StubeIcon('household'),
        title: Text(household.name),
        trailing: household.current
            ? const StubeIcon('check', semanticLabel: 'Current')
            : null,
        selected: household.current,
        onTap: () => Navigator.of(context).pop(household),
      ),
    );
    if (target == null || target.current || !mounted) return;
    await _switch(target.id);
  }

  Future<void> _switch(String id) async {
    final target = _choice(id);
    if (target == null || _switching) return;
    setState(() {
      _switching = true;
      _notice = null;
      _failedTarget = null;
      _signInRequired = false;
    });
    final HouseholdSwitch outcome;
    try {
      outcome = await widget.switchTo(target);
    } on Object {
      if (mounted) _failedSwitch(target);
      return;
    }
    if (!mounted) return;
    switch (outcome) {
      case HouseholdSwitch.switched:
        // The shell rebuilds everything for the new household; this row goes with it.
        break;
      case HouseholdSwitch.notAMember:
        setState(() => _removeTarget(target));
        unawaited(_load(refusedId: target.id));
      case HouseholdSwitch.signInRequired:
        _signInRequired = true;
        _failedSwitch(target);
      case HouseholdSwitch.failed:
        _failedSwitch(target);
    }
  }

  void _removeTarget(MyHousehold target) {
    _households = _households?.where((item) => item.id != target.id).toList();
    _switching = false;
    _failedTarget = null;
    _notice =
        'You are no longer a member of ${target.name}. It was taken off your list.';
  }

  void _failedSwitch(MyHousehold target) {
    setState(() => _offerRetry(target));
    unawaited(_load());
  }

  void _offerRetry(MyHousehold target) {
    final stay = _current?.name;
    _switching = false;
    _failedTarget = target;
    final reason = _signInRequired
        ? '${target.name} needs you to sign in again before you can open it.'
        : "Couldn't switch to ${target.name}.";
    _notice = stay == null ? reason : "$reason You're still in $stay.";
  }

  Widget _name(List<MyHousehold>? households) {
    final name = _current?.name;
    if (name == null) return const SizedBox.shrink();
    final text = Text(name, maxLines: 1, overflow: TextOverflow.ellipsis);
    if ((households?.length ?? 0) < 2) return text;
    return Align(
      alignment: AlignmentDirectional.centerStart,
      child: Tooltip(
        message: 'Switch household',
        child: TextButton(
          onPressed: _switching ? null : _choose,
          style: touchTarget(),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: <Widget>[
              Flexible(child: text),
              const StubeIcon('chevron-down'),
            ],
          ),
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final households = _households;
    final problem = _problem;
    final notice = _notice;
    final retrying = _failedTarget;
    final Widget row;
    if (widget.compact) {
      row = _name(households);
    } else if (households == null && problem != null) {
      row = Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: <Widget>[
          Semantics(
            liveRegion: true,
            child: const StubeMessageBlock.error(
              message: "Couldn't load your households.",
            ),
          ),
          TextButton(
            onPressed: _mustSignInAgain ? widget.onSignInAgain : _refresh,
            style: touchTarget(),
            child: Text(_mustSignInAgain ? 'Sign in again' : 'Try again'),
          ),
        ],
      );
    } else {
      final choices = (households?.length ?? 0) > 1;
      row = Row(
        children: [
          Expanded(
            child: Semantics(
              hint: choices ? 'Choose another household' : null,
              child: StubeValueTile(
                title: 'Household',
                icon: 'household',
                value: households == null
                    ? 'Loading…'
                    : (_current?.name ?? 'Unknown'),
                onTap: choices && !_switching ? _choose : null,
              ),
            ),
          ),
          if (households != null)
            IconButton(
              tooltip: 'Refresh households',
              onPressed: _switching ? null : _refresh,
              icon: const Icon(Icons.refresh),
            ),
        ],
      );
    }
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: <Widget>[
        row,
        if (_current case final current?
            when !widget.compact && _problem == null && !_switching)
          StubeValueTile(
            title: 'Household members',
            value: 'People and roles',
            onTap: () => widget.openMembers(current),
          ),
        if (notice != null) ...<Widget>[
          SizedBox(height: tokens.space2),
          Semantics(
            liveRegion: true,
            child: StubeMessageBlock.error(message: notice),
          ),
          if (retrying != null)
            TextButton(
              onPressed: _switching
                  ? null
                  : _signInRequired
                  ? widget.onSignInAgain
                  : () => unawaited(_switch(retrying.id)),
              style: touchTarget(),
              child: Text(_signInRequired ? 'Sign in again' : 'Try again'),
            ),
        ],
      ],
    );
  }
}
