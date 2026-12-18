import 'dart:async';

import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import '../modules_index.dart';
import '../signed_in_page.dart';

/// What General shows for a signed-in account: the household's modules as destinations, sorted
/// by name, and Settings last (mobile-apps task 25.1).
///
/// One list of the household's modules, read through [session] when the page opens, when the app
/// returns to the foreground and when the person retries, feeds the bar, each module's page and
/// Settings → Modules, so they cannot disagree. Every refresh replaces it whole, so a module that
/// is turned off, a denied list or another account leaves no page, row or link behind. Live
/// module-state events are task 25.3. Module pages are hosted by groups 22 and 24; until they
/// ship, a module's page offers Open in browser (mobile-apps amendment A5).
class ModuleShell extends StatefulWidget {
  /// Creates the shell for [session].
  const ModuleShell({
    required this.session,
    required this.sessions,
    required this.httpClient,
    required this.onSignInAgain,
    required this.onSignedOut,
    this.openInBrowser = openInPlatformBrowser,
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

  /// Opens a module's link in the platform browser; a test passes a fake.
  final ModuleBrowserLauncher openInBrowser;

  /// Ends the account's session once the server confirms its sign-in was revoked; by default the
  /// shell signs the account out.
  final Future<void> Function(AccountSession session)? onAuthenticationFailure;

  @override
  State<ModuleShell> createState() => _ModuleShellState();
}

const _settingsId = 'settings';

/// What the app can do for a module today: nothing native or web is hosted yet (groups 22, 24).
ModuleHostMode _hostModeOf(ModuleItem module) => ModuleHostMode.browser;

class _ModuleShellState extends State<ModuleShell> with WidgetsBindingObserver {
  /// The household's modules as last read, or null before the first read and after a list that
  /// can no longer be used. The Modules screen follows it.
  final ValueNotifier<List<ModuleItem>?> _modules = ValueNotifier(null);
  Route<void>? _modulesRoute;
  NavigatorState? _navigator;
  StubeProblem? _problem;
  String _open = _settingsId;
  int _generation = 0;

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
    final route = _modulesRoute;
    final navigator = _navigator;
    if (route != null && navigator != null) {
      // The tree is locked while this runs; take the screen off right after.
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (route.isActive) navigator.removeRoute(route);
      });
    }
    _modules.dispose();
    super.dispose();
  }

  void _openModules() {
    final navigator = _navigator = Navigator.of(context);
    final route = MaterialPageRoute<void>(
      builder: (context) => ValueListenableBuilder<List<ModuleItem>?>(
        valueListenable: _modules,
        builder: (context, modules, _) => Scaffold(
          appBar: AppBar(title: const Text('Modules')),
          body: modules == null
              ? const StubeLoading()
              : ModulesIndex(
                  modules: modules,
                  serverOrigin: widget.session.server.origin,
                  hostModeOf: _hostModeOf,
                  openInBrowser: widget.openInBrowser,
                ),
        ),
      ),
    );
    _modulesRoute = route;
    unawaited(
      navigator.push(route).whenComplete(() {
        if (_modulesRoute == route) _modulesRoute = null;
      }),
    );
  }

  void _closeModules() {
    final route = _modulesRoute;
    if (route != null && route.isActive) _navigator?.removeRoute(route);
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
    final generation = ++_generation;
    final client = HouseholdModulesClient(
      session: widget.session,
      httpClient: widget.httpClient,
      isCurrent: () => mounted && generation == _generation,
      onAuthenticationFailure: _endSession,
    );
    List<ModuleItem> found;
    try {
      found = await client.listModules();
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
    }
    if (!mounted || generation != _generation) return;
    _loaded(found);
  }

  bool _mustSignInAgain(StubeProblem problem) =>
      problem.status == 401 || problem.type == 'urn:stube:problem:forbidden';

  void _failed(StubeProblem problem) {
    final keep = _modules.value != null && !_mustSignInAgain(problem);
    if (keep) {
      ScaffoldMessenger.of(context).showSnackBar(
        const SnackBar(content: Text("Couldn't refresh your apps.")),
      );
      return;
    }
    _closeModules();
    _modules.value = null;
    setState(() => _problem = problem);
  }

  void _loaded(List<ModuleItem> items) {
    final found = moduleDestinations(items);
    final before = _modules.value == null
        ? null
        : moduleDestinations(_modules.value!);
    var turnedOff = '';
    var open = _open;
    if (open != _settingsId && !found.any((m) => m.id == open)) {
      final gone = before?.where((m) => m.id == open);
      turnedOff = gone == null || gone.isEmpty ? '' : gone.first.name;
      open = found.isEmpty ? _settingsId : found.first.id;
    } else if (before == null && found.isNotEmpty) {
      open = found.first.id;
    }
    _modules.value = items;
    setState(() {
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
    final items = _modules.value;
    if (items == null) return const Scaffold(body: StubeLoading());
    final modules = moduleDestinations(items);
    final enabled = items.where((module) => module.enabled).length;
    final settings = SignedInPage(
      session: widget.session,
      sessions: widget.sessions,
      onSignedOut: widget.onSignedOut,
      intro: modules.isEmpty
          ? 'No apps are turned on for this household.'
          : null,
      extra: StubeValueTile(
        icon: 'grid',
        title: 'Modules',
        value: enabled == 1 ? '1 turned on' : '$enabled turned on',
        onTap: _openModules,
      ),
    );
    // A bar needs two destinations; a household with no apps has only Settings to show.
    if (modules.isEmpty) return settings;
    final byId = {for (final module in items) module.id: module};
    final destinations = <StubeDestination>[
      for (final module in modules)
        StubeDestination(
          label: module.name,
          icon: module.icon,
          page: ListView(
            children: <Widget>[
              ModuleBrowserRow(
                key: ValueKey<String>(module.id),
                module: byId[module.id]!,
                serverOrigin: widget.session.server.origin,
                mode: _hostModeOf(byId[module.id]!),
                openInBrowser: widget.openInBrowser,
              ),
            ],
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
    return StubeScaffold(
      destinations: destinations,
      current: current,
      onSelected: (index) => setState(() => _open = ids[index]),
    );
  }
}
