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
/// household says so, takes it off the list and keeps the current household.
class HouseholdSwitcher extends StatefulWidget {
  /// Creates the row for [session]; [switchTo] runs the switch the person chose.
  const HouseholdSwitcher({
    required this.session,
    required this.httpClient,
    required this.switchTo,
    required this.onSignInAgain,
    required this.onAuthenticationFailure,
    super.key,
  });

  /// The signed-in account whose households are listed.
  final AccountSession session;

  /// The client every request goes through.
  final http.Client httpClient;

  /// Switches to the chosen household.
  final SwitchHousehold switchTo;

  /// Starts sign-in again, when the token may not read the households.
  final VoidCallback onSignInAgain;

  /// Ends the session once the server confirms its sign-in was revoked.
  final Future<void> Function(AccountSession session) onAuthenticationFailure;

  @override
  State<HouseholdSwitcher> createState() => _HouseholdSwitcherState();
}

class _HouseholdSwitcherState extends State<HouseholdSwitcher> {
  List<MyHousehold>? _households;
  StubeProblem? _problem;
  MyHousehold? _failedTarget;
  String? _notice;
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

  Future<void> _load() async {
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
      _households = found;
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

  Future<void> _choose() async {
    final households = _households;
    if (households == null || _switching) return;
    final target = await showModalBottomSheet<MyHousehold>(
      context: context,
      showDragHandle: true,
      isScrollControlled: true,
      useSafeArea: true,
      builder: (context) => Padding(
        padding: EdgeInsets.only(
          bottom: MediaQuery.viewInsetsOf(context).bottom,
        ),
        child: _HouseholdChoices(households),
      ),
    );
    if (target == null || target.current || !mounted) return;
    await _switch(target);
  }

  Future<void> _switch(MyHousehold target) async {
    setState(() {
      _switching = true;
      _notice = null;
      _failedTarget = null;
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
        setState(() {
          _switching = false;
          _notice =
              'You are no longer a member of ${target.name}. It was taken off your list.';
        });
        unawaited(_load());
      case HouseholdSwitch.failed:
        _failedSwitch(target);
    }
  }

  void _failedSwitch(MyHousehold target) {
    final stay = _current?.name;
    setState(() {
      _switching = false;
      _failedTarget = target;
      _notice = stay == null
          ? "Couldn't switch to ${target.name}."
          : "Couldn't switch to ${target.name}. You're still in $stay.";
    });
    unawaited(_load());
  }

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final households = _households;
    final problem = _problem;
    final notice = _notice;
    final retrying = _failedTarget;
    final Widget row;
    if (households == null && problem != null) {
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
            onPressed: _mustSignInAgain
                ? widget.onSignInAgain
                : () => unawaited(_load()),
            style: touchTarget(),
            child: Text(_mustSignInAgain ? 'Sign in again' : 'Try again'),
          ),
        ],
      );
    } else {
      final choices = (households?.length ?? 0) > 1;
      row = Semantics(
        hint: choices ? 'Choose another household' : null,
        child: StubeValueTile(
          title: 'Household',
          icon: 'household',
          value: households == null
              ? 'Loading…'
              : (_current?.name ?? 'Unknown'),
          onTap: choices && !_switching ? _choose : null,
        ),
      );
    }
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: <Widget>[
        row,
        if (notice != null) ...<Widget>[
          SizedBox(height: tokens.space2),
          Semantics(
            liveRegion: true,
            child: StubeMessageBlock.error(message: notice),
          ),
          if (retrying != null)
            TextButton(
              onPressed: _switching ? null : () => unawaited(_switch(retrying)),
              style: touchTarget(),
              child: const Text('Try again'),
            ),
        ],
      ],
    );
  }
}

class _HouseholdChoices extends StatefulWidget {
  const _HouseholdChoices(this.households);

  final List<MyHousehold> households;

  @override
  State<_HouseholdChoices> createState() => _HouseholdChoicesState();
}

class _HouseholdChoicesState extends State<_HouseholdChoices> {
  final _filter = TextEditingController();

  @override
  void dispose() {
    _filter.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final query = _filter.text.trim().toLowerCase();
    final matches = widget.households
        .where((household) => household.name.toLowerCase().contains(query))
        .toList();
    return StubeSheet(
      title: 'Switch household',
      children: <Widget>[
        Flexible(
          child: ListView(
            shrinkWrap: true,
            children: <Widget>[
              if (widget.households.length > 2)
                Padding(
                  padding: EdgeInsets.all(tokens.space4),
                  child: StubeFilterField(
                    label: 'Filter households',
                    clearTooltip: 'Clear household filter',
                    controller: _filter,
                    onChanged: () => setState(() {}),
                  ),
                ),
              if (matches.isEmpty)
                Padding(
                  padding: EdgeInsets.all(tokens.space4),
                  child: Semantics(
                    liveRegion: true,
                    child: const Text('No matching households'),
                  ),
                ),
              for (final household in matches)
                ListTile(
                  leading: const StubeIcon('household'),
                  title: Text(household.name),
                  trailing: household.current
                      ? const StubeIcon('check', semanticLabel: 'Current')
                      : null,
                  selected: household.current,
                  onTap: () => Navigator.of(context).pop(household),
                ),
            ],
          ),
        ),
      ],
    );
  }
}
