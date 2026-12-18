import 'dart:async';

import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import '../household_switcher.dart';
import '../signed_in_page.dart';

/// What General shows for a signed-in account: the household's modules as destinations, sorted
/// by name, and Settings last (mobile-apps task 25.1).
///
/// The list is read through [session] when the page opens, when the app returns to the
/// foreground and when the person retries. Live module-state events are task 25.3. Module pages
/// are hosted by groups 22 and 24; until they ship a module's page says so.
class ModuleShell extends StatefulWidget {
  /// Creates the shell for [session].
  const ModuleShell({
    required this.session,
    required this.sessions,
    required this.httpClient,
    required this.onSignInAgain,
    required this.onSignedOut,
    this.onAuthenticationFailure,
    super.key,
  });

  /// The signed-in account.
  final AccountSession session;

  /// Signs the account out.
  final AccountSessions sessions;

  /// The client every request goes through.
  final http.Client httpClient;

  /// Starts sign-in again on the account's server, when the token can no longer read the list.
  final VoidCallback onSignInAgain;

  /// Called once the account is signed out, with a quiet notice when something stayed behind.
  final void Function(Server server, String? notice) onSignedOut;

  /// Ends the account's session once the server confirms its sign-in was revoked; by default the
  /// shell signs the account out.
  final Future<void> Function(AccountSession session)? onAuthenticationFailure;

  @override
  State<ModuleShell> createState() => _ModuleShellState();
}

const _settingsId = 'settings';

class _ModuleShellState extends State<ModuleShell> with WidgetsBindingObserver {
  List<ModuleDestination>? _modules;
  StubeProblem? _problem;
  String _open = _settingsId;
  int _generation = 0;
  bool _refreshPending = false;

  /// The household a switch is moving to; the page is covered until the exchange answers.
  MyHousehold? _switching;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    unawaited(_refresh());
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    _generation++;
    super.dispose();
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == AppLifecycleState.resumed) unawaited(_refresh());
  }

  Future<void> _endSession(AccountSession session) async {
    final custom = widget.onAuthenticationFailure;
    if (custom != null) return custom(session);
    final outcome = await widget.sessions.signOut(session);
    if (mounted && outcome is AccountSignedOut) {
      widget.onSignedOut(session.server, 'Sign in again to continue.');
    }
  }

  Future<void> _refresh() async {
    _refreshPending = true;
    if (_switching != null) return;
    final generation = ++_generation;
    final client = HouseholdModulesClient(
      session: widget.session,
      httpClient: widget.httpClient,
      isCurrent: () => mounted && generation == _generation,
      onAuthenticationFailure: _endSession,
    );
    List<ModuleDestination> found;
    try {
      found = await client.listDestinations();
    } on StubeProblem catch (problem) {
      if (!mounted || generation != _generation) return;
      _failed(problem);
      return;
    } on Object {
      if (!mounted || generation != _generation) return;
      _failed(
        const StubeProblem(
          type: 'urn:stube:problem:unavailable',
          title: "Couldn't load your apps",
          status: 503,
        ),
      );
      return;
    } finally {
      if (generation == _generation) _refreshPending = false;
    }
    if (!mounted || generation != _generation) return;
    _loaded(found);
  }

  /// Moves the account to [target] and, once the server moved the token, drops everything read
  /// for the old household and reads the new household's modules.
  ///
  /// Ignore old replies as soon as the switch starts. Even a denied list request must
  /// leave the switching screen in place until the exchange settles.
  Future<HouseholdSwitch> _switchHousehold(MyHousehold target) async {
    if (_switching != null) return HouseholdSwitch.failed;
    _generation++;
    setState(() => _switching = target);
    HouseholdSwitch outcome;
    try {
      outcome = await widget.session.tokens.switchHousehold(target.id);
    } on Object {
      outcome = HouseholdSwitch.failed;
    }
    if (!mounted) return outcome;
    switch (outcome) {
      case HouseholdSwitch.switched:
        setState(() {
          _switching = null;
          _modules = null;
          _problem = null;
          _open = _settingsId;
        });
        ScaffoldMessenger.of(
          context,
        ).showSnackBar(SnackBar(content: Text('Switched to ${target.name}')));
      case HouseholdSwitch.notAMember:
        setState(() => _switching = null);
      case HouseholdSwitch.failed:
        setState(() => _switching = null);
        if (widget.session.tokens.serverConfirmedRevocation) {
          await _endSession(widget.session);
          return outcome;
        }
    }
    // Resume any missed foreground refresh against the household that is active now.
    if (outcome == HouseholdSwitch.switched || _refreshPending) {
      unawaited(_refresh());
    }
    return outcome;
  }

  bool _mustSignInAgain(StubeProblem problem) =>
      problem.status == 401 || problem.type == 'urn:stube:problem:forbidden';

  void _failed(StubeProblem problem) {
    final keep = _modules != null && !_mustSignInAgain(problem);
    if (keep) {
      ScaffoldMessenger.of(context).showSnackBar(
        const SnackBar(content: Text("Couldn't refresh your apps.")),
      );
      return;
    }
    setState(() {
      _modules = null;
      _problem = problem;
    });
  }

  void _loaded(List<ModuleDestination> found) {
    final before = _modules;
    var turnedOff = '';
    var open = _open;
    if (open != _settingsId && !found.any((m) => m.id == open)) {
      final gone = before?.where((m) => m.id == open);
      turnedOff = gone == null || gone.isEmpty ? '' : gone.first.name;
      open = found.isEmpty ? _settingsId : found.first.id;
    } else if (before == null && found.isNotEmpty) {
      open = found.first.id;
    }
    setState(() {
      _modules = found;
      _problem = null;
      _open = open;
    });
    if (turnedOff.isNotEmpty) {
      ScaffoldMessenger.of(context)
          .showSnackBar(SnackBar(content: Text('$turnedOff was turned off')));
    }
  }

  @override
  Widget build(BuildContext context) {
    final problem = _problem;
    if (problem != null) {
      return Scaffold(
        body: SafeArea(
          child: Column(
            children: <Widget>[
              Expanded(
                child: StubeProblemView(
                  problem: problem,
                  onRetry: _mustSignInAgain(problem)
                      ? null
                      : () => unawaited(_refresh()),
                ),
              ),
              if (_mustSignInAgain(problem))
                Padding(
                  padding: EdgeInsets.all(
                    Theme.of(context).extension<StubeTokens>()!.space4,
                  ),
                  child: FilledButton(
                    onPressed: widget.onSignInAgain,
                    child: const Text('Sign in again'),
                  ),
                ),
            ],
          ),
        ),
      );
    }
    final modules = _modules;
    if (modules == null) return const Scaffold(body: StubeLoading());
    final settings = SignedInPage(
      session: widget.session,
      sessions: widget.sessions,
      onSignedOut: widget.onSignedOut,
      household: HouseholdSwitcher(
        key: ValueKey(widget.session.record.accountKey),
        session: widget.session,
        httpClient: widget.httpClient,
        switchTo: _switchHousehold,
        onSignInAgain: widget.onSignInAgain,
        onAuthenticationFailure: _endSession,
      ),
      intro: modules.isEmpty
          ? 'No apps are turned on for this household.'
          : null,
    );
    // A bar needs two destinations; a household with no apps has only Settings to show.
    if (modules.isEmpty) return _whileSwitching(settings);
    final destinations = <StubeDestination>[
      for (final module in modules)
        StubeDestination(
          label: module.name,
          icon: module.icon,
          page: StubeEmptyState(
            title: module.name,
            icon: module.icon,
            description: 'This app opens here in a later release of Stube Hub.',
          ),
        ),
      StubeDestination(
        label: 'Settings',
        icon: 'settings',
        title: 'Settings',
        page: settings,
      ),
    ];
    final ids = [for (final module in modules) module.id, _settingsId];
    final current = ids.indexOf(_open).clamp(0, ids.length - 1);
    return _whileSwitching(
      StubeScaffold(
        destinations: destinations,
        current: current,
        onSelected: (index) => setState(() => _open = ids[index]),
      ),
    );
  }

  /// Covers [page] while a switch runs, so nothing of the old household can be read or acted on
  /// (Sign out included) until the token has moved or the switch has failed.
  Widget _whileSwitching(Widget page) {
    final target = _switching;
    return Stack(
      children: <Widget>[
        Positioned.fill(
          child: ExcludeFocus(
            excluding: target != null,
            child: ExcludeSemantics(excluding: target != null, child: page),
          ),
        ),
        if (target != null)
          Positioned.fill(
            child: AbsorbPointer(
              child: Material(
                color: Theme.of(context).colorScheme.surface,
                child: StubeLoading(label: 'Switching to ${target.name}…'),
              ),
            ),
          ),
      ],
    );
  }
}
