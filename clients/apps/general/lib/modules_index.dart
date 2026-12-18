import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';
import 'package:url_launcher/url_launcher.dart';

/// How the General app runs a module (mobile-apps design D9, D10).
enum ModuleHostMode {
  /// A compiled-in native package.
  native('Native'),

  /// The module's web bundle in the app's web host.
  web('Web'),

  /// Neither: the module is reachable only in the platform browser.
  browser('Browser');

  const ModuleHostMode(this.label);

  /// The word the module index shows.
  final String label;
}

/// Opens [url] in the platform browser; true when the platform took it.
typedef ModuleBrowserLauncher = Future<bool> Function(Uri url);

/// The default [ModuleBrowserLauncher]: an external browser, never an in-app view, so the app's
/// session stays out of the page.
Future<bool> openInPlatformBrowser(Uri url) =>
    launchUrl(url, mode: LaunchMode.externalApplication);

final RegExp _moduleId = RegExp(r'^[a-z][a-z0-9-]{0,31}$');

/// The module's link base, `<origin>/app/<module>`, or null when it cannot be linked safely.
///
/// Only the scheme, host and port of [serverOrigin] are used, so no user info, query or
/// fragment of the server entry reaches the browser. A [moduleId] outside the SDK's id syntax
/// cannot change the path.
Uri? moduleAppUrl(Uri serverOrigin, String moduleId) {
  final webScheme =
      serverOrigin.scheme == 'https' || serverOrigin.scheme == 'http';
  if (!webScheme ||
      serverOrigin.host.isEmpty ||
      !_moduleId.hasMatch(moduleId)) {
    return null;
  }
  return canonicalOrigin(serverOrigin).replace(pathSegments: ['app', moduleId]);
}

/// One module's name, icon, version, mode, link base and "Open in browser" action: the row of the
/// Modules index and the page of a destination the app cannot host yet (mobile-apps D10).
///
/// It owns the open attempt's state (opening, failed, try again) for [module] alone, so a module
/// that leaves the list takes its failed-open message with it. Needs the Stube theme above it.
class ModuleBrowserRow extends StatefulWidget {
  /// Creates the row for [module] on the signed-in server at [serverOrigin].
  const ModuleBrowserRow({
    required this.module,
    required this.serverOrigin,
    required this.mode,
    required this.openInBrowser,
    super.key,
  });

  /// The module as the server returned it.
  final ModuleItem module;

  /// The signed-in server's origin; the link stays on it.
  final Uri serverOrigin;

  /// How the app runs the module.
  final ModuleHostMode mode;

  /// Opens the link in the platform browser.
  final ModuleBrowserLauncher openInBrowser;

  /// The name the module's navigation entry gives it, or its id.
  static String nameOf(ModuleItem module) =>
      moduleDestination(module)?.name ?? module.id;

  @override
  State<ModuleBrowserRow> createState() => _ModuleBrowserRowState();
}

class _ModuleBrowserRowState extends State<ModuleBrowserRow> {
  bool _opening = false;
  bool _failed = false;

  Uri? get _link => moduleAppUrl(widget.serverOrigin, widget.module.id);

  @override
  void didUpdateWidget(ModuleBrowserRow old) {
    super.didUpdateWidget(old);
    if (moduleAppUrl(old.serverOrigin, old.module.id) != _link) _failed = false;
  }

  Future<void> _open(Uri url) async {
    setState(() {
      _opening = true;
      _failed = false;
    });
    var opened = false;
    try {
      opened = await widget.openInBrowser(url);
    } on Object {
      opened = false;
    }
    if (!mounted) return;
    setState(() {
      _opening = false;
      _failed = !opened;
    });
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final tokens = theme.extension<StubeTokens>()!;
    final quiet = theme.textTheme.bodySmall?.copyWith(
      color: theme.colorScheme.onSurfaceVariant,
    );
    final name = ModuleBrowserRow.nameOf(widget.module);
    final icon = moduleDestination(widget.module)?.icon ?? StubeIcon.fallback;
    final url = _link;
    return Padding(
      padding: EdgeInsets.symmetric(
        horizontal: tokens.space4,
        vertical: tokens.space2,
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: <Widget>[
          MergeSemantics(
            child: Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: <Widget>[
                StubeIcon(icon),
                SizedBox(width: tokens.space3),
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: <Widget>[
                      Text(name, style: theme.textTheme.titleMedium),
                      Text(
                        '${widget.mode.label} · Version ${widget.module.version}',
                        style: quiet,
                      ),
                      if (url != null) Text(url.toString(), style: quiet),
                    ],
                  ),
                ),
              ],
            ),
          ),
          if (url != null)
            TextButton(
              onPressed: _opening ? null : () => _open(url),
              child: Semantics(
                label: 'Open $name in browser',
                excludeSemantics: true,
                child: const Text('Open in browser'),
              ),
            ),
          if (_failed)
            Semantics(
              liveRegion: true,
              child: StubeMessageBlock.error(
                message: "$name couldn't be opened in the browser.",
              ),
            ),
          if (_failed && url != null)
            TextButton(
              onPressed: _opening ? null : () => _open(url),
              child: Semantics(
                label: 'Try again with $name',
                excludeSemantics: true,
                child: const Text('Try again'),
              ),
            ),
        ],
      ),
    );
  }
}

/// Settings → Modules (mobile-apps design D10, guideline 4.7.4): every enabled module, as a
/// [ModuleBrowserRow].
///
/// [modules] is the household's module list from `GET /household/modules`; a module that is not
/// enabled is not listed, one without a navigation entry is listed by its id. [hostModeOf] states
/// what the app can actually do for each module, so the index never claims native or web support
/// the app lacks. Needs the Stube theme above it.
class ModulesIndex extends StatelessWidget {
  /// Creates the index for the signed-in server at [serverOrigin].
  const ModulesIndex({
    required this.modules,
    required this.serverOrigin,
    required this.hostModeOf,
    this.openInBrowser = openInPlatformBrowser,
    super.key,
  });

  /// The household's modules as the server returned them.
  final List<ModuleItem> modules;

  /// The signed-in server's origin; links stay on it.
  final Uri serverOrigin;

  /// How the app runs a module.
  final ModuleHostMode Function(ModuleItem module) hostModeOf;

  /// Opens a link in the platform browser; a test passes a fake.
  final ModuleBrowserLauncher openInBrowser;

  @override
  Widget build(BuildContext context) {
    final rows = modules.where((module) => module.enabled).toList()
      ..sort((a, b) {
        final byName = ModuleBrowserRow.nameOf(a)
            .toLowerCase()
            .compareTo(ModuleBrowserRow.nameOf(b).toLowerCase());
        return byName != 0 ? byName : a.id.compareTo(b.id);
      });
    if (rows.isEmpty) {
      return const StubeEmptyState(
        title: 'No modules are turned on',
        description: 'Modules your household turns on appear here.',
        icon: 'grid',
      );
    }
    return ListView(
      children: <Widget>[
        for (final module in rows)
          ModuleBrowserRow(
            key: ValueKey<String>(module.id),
            module: module,
            serverOrigin: serverOrigin,
            mode: hostModeOf(module),
            openInBrowser: openInBrowser,
          ),
      ],
    );
  }
}
