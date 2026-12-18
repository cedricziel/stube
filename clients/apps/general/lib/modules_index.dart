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

/// Settings → Modules (mobile-apps design D10, guideline 4.7.4): every enabled module with its
/// name, icon, version, how the app runs it and its link base, and an "Open in browser" action.
///
/// [modules] is `ModulesPage.items` of `GET /household/modules`; a module that is not enabled
/// is not listed. [hostModeOf] states what the app can actually do for each module, so the index
/// never claims native or web support the app lacks. Needs the Stube theme above it.
class ModulesIndex extends StatefulWidget {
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
  State<ModulesIndex> createState() => _ModulesIndexState();
}

class _ModulesIndexState extends State<ModulesIndex> {
  final Set<String> _opening = <String>{};
  final Set<String> _failed = <String>{};

  Future<void> _open(String id, Uri url) async {
    setState(() {
      _opening.add(id);
      _failed.remove(id);
    });
    var opened = false;
    try {
      opened = await widget.openInBrowser(url);
    } on Object {
      opened = false;
    }
    if (!mounted) return;
    setState(() {
      _opening.remove(id);
      if (!opened) _failed.add(id);
    });
  }

  @override
  Widget build(BuildContext context) {
    final rows =
        widget.modules
            .where((module) => module.enabled)
            .map(_Entry.new)
            .toList()
          ..sort();
    if (rows.isEmpty) {
      return const StubeEmptyState(
        title: 'No modules are turned on',
        description: 'Modules your household turns on appear here.',
        icon: 'grid',
      );
    }
    return ListView(
      children: <Widget>[
        for (final entry in rows)
          _ModuleRow(
            key: ValueKey<String>(entry.module.id),
            name: entry.name,
            icon: entry.icon,
            version: entry.module.version,
            mode: widget.hostModeOf(entry.module),
            link: moduleAppUrl(widget.serverOrigin, entry.module.id),
            failed: _failed.contains(entry.module.id),
            opening: _opening.contains(entry.module.id),
            onOpen: (url) => _open(entry.module.id, url),
          ),
      ],
    );
  }
}

/// A listed module with the name and icon its navigation entry gives it.
class _Entry implements Comparable<_Entry> {
  _Entry(this.module);

  final ModuleItem module;

  Map<String, Object?>? get _nav {
    final nav = module.surface?['nav'];
    return nav is Map<String, Object?> ? nav : null;
  }

  String get name {
    final name = _nav?['name'];
    return name is String && name.isNotEmpty ? name : module.id;
  }

  String get icon {
    final icon = _nav?['icon'];
    return icon is String ? icon : StubeIcon.fallback;
  }

  @override
  int compareTo(_Entry other) {
    final byName = name.toLowerCase().compareTo(other.name.toLowerCase());
    return byName != 0 ? byName : module.id.compareTo(other.module.id);
  }
}

class _ModuleRow extends StatelessWidget {
  const _ModuleRow({
    required this.name,
    required this.icon,
    required this.version,
    required this.mode,
    required this.link,
    required this.failed,
    required this.opening,
    required this.onOpen,
    super.key,
  });

  final String name;
  final String icon;
  final String version;
  final ModuleHostMode mode;
  final Uri? link;
  final bool failed;
  final bool opening;
  final void Function(Uri url) onOpen;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final tokens = theme.extension<StubeTokens>()!;
    final quiet = theme.textTheme.bodySmall?.copyWith(
      color: theme.colorScheme.onSurfaceVariant,
    );
    final url = link;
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
                      Text('${mode.label} · Version $version', style: quiet),
                      if (url != null) Text(url.toString(), style: quiet),
                    ],
                  ),
                ),
              ],
            ),
          ),
          if (url != null)
            TextButton(
              onPressed: opening ? null : () => onOpen(url),
              child: Semantics(
                label: 'Open $name in browser',
                excludeSemantics: true,
                child: const Text('Open in browser'),
              ),
            ),
          if (failed)
            Semantics(
              liveRegion: true,
              child: StubeMessageBlock.error(
                message: "$name couldn't be opened in the browser.",
              ),
            ),
          if (failed && url != null)
            TextButton(
              onPressed: opening ? null : () => onOpen(url),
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
