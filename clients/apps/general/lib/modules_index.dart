import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';
import 'package:url_launcher/url_launcher.dart';

import 'copy_address_button.dart';
import 'private_link.dart';
import 'share_address_button.dart';
import 'texts/hub_texts.dart';

/// How the General app runs a module (mobile-apps design D9, D10).
enum ModuleHostMode {
  /// A compiled-in native package.
  native,

  /// The module's web bundle in the app's web host.
  web,

  /// Neither: the module is reachable only in the platform browser.
  browser;

  /// The word the module index shows.
  String label(HubTexts says) => switch (this) {
    native => says.runsNative,
    web => says.runsWeb,
    browser => says.runsInBrowser,
  };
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
/// cannot change the path. [path] is a page inside the module that the app already checked.
Uri? moduleAppUrl(Uri serverOrigin, String moduleId, [String path = '']) {
  final webScheme =
      serverOrigin.scheme == 'https' || serverOrigin.scheme == 'http';
  if (!webScheme ||
      serverOrigin.host.isEmpty ||
      !_moduleId.hasMatch(moduleId)) {
    return null;
  }
  return canonicalOrigin(serverOrigin).replace(
    pathSegments: [
      'app',
      moduleId,
      ...path.split('/').where((segment) => segment.isNotEmpty),
    ],
  );
}

/// How [ModuleBrowserAction] looks: a quiet text action inside a list row, or the one prominent
/// action of a page.
enum ModuleBrowserActionVariant {
  /// A text button, for a row that already carries the module's details.
  quiet,

  /// A filled button, for a page whose purpose is to open the module.
  primary,
}

/// "Open in browser" for one module, with its open attempt's state: opening, failed, try again.
///
/// The index row and the destination landing share it, so both open, fail and retry the same way
/// (mobile-apps D10). It offers nothing when [serverOrigin] or the module id cannot be linked
/// safely, and it clears a failed-open message when the link changes. Needs the Stube theme above
/// it.
class ModuleBrowserAction extends StatefulWidget {
  /// Creates the action for [module] on the server at [serverOrigin].
  const ModuleBrowserAction({
    required this.module,
    required this.serverOrigin,
    required this.openInBrowser,
    this.path = '',
    this.variant = ModuleBrowserActionVariant.quiet,
    super.key,
  });

  /// The module as the server returned it.
  final ModuleItem module;

  /// The signed-in server's origin; the link stays on it.
  final Uri serverOrigin;

  /// Opens the link in the platform browser.
  final ModuleBrowserLauncher openInBrowser;

  /// The page inside the module to open; empty for its start.
  final String path;

  /// Which look the action has.
  final ModuleBrowserActionVariant variant;

  @override
  State<ModuleBrowserAction> createState() => _ModuleBrowserActionState();
}

class _ModuleBrowserActionState extends State<ModuleBrowserAction> {
  bool _opening = false;
  bool _failed = false;

  Uri? get _link =>
      moduleAppUrl(widget.serverOrigin, widget.module.id, widget.path);

  @override
  void didUpdateWidget(ModuleBrowserAction old) {
    super.didUpdateWidget(old);
    if (moduleAppUrl(old.serverOrigin, old.module.id, old.path) != _link) {
      _failed = false;
    }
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
      _failed = !opened && url == _link;
    });
  }

  @override
  Widget build(BuildContext context) {
    final url = _link;
    if (url == null) return const SizedBox.shrink();
    final says = HubTexts.ofScreen(context);
    final name = ModuleBrowserRow.nameOf(widget.module, context);
    final onPressed = _opening ? null : () => _open(url);
    final label = Semantics(
      label: says.openAppInBrowser(name),
      excludeSemantics: true,
      child: Text(says.openInBrowser),
    );
    final primary = widget.variant == ModuleBrowserActionVariant.primary;
    return Column(
      crossAxisAlignment: !primary
          ? CrossAxisAlignment.start
          : StubeScaffold.isWide(context)
          ? CrossAxisAlignment.center
          : CrossAxisAlignment.stretch,
      children: <Widget>[
        if (primary)
          FilledButton(onPressed: onPressed, style: touchTarget(), child: label)
        else
          TextButton(onPressed: onPressed, child: label),
        if (_failed)
          Semantics(
            liveRegion: true,
            child: StubeMessageBlock.error(
              message: says.notOpenedInBrowser(name),
            ),
          ),
        if (_failed)
          TextButton(
            onPressed: onPressed,
            style: primary ? touchTarget() : null,
            child: Semantics(
              label: says.tryAgainWith(name),
              excludeSemantics: true,
              child: Text(says.tryAgain),
            ),
          ),
      ],
    );
  }
}

/// One module's name, icon, version, mode, link base and "Open in browser" action: the row of
/// Settings → Modules (mobile-apps D10). The destination of a module the app cannot host yet is
/// a [ModuleBrowserLanding], which leaves these details here.
///
/// The open attempt's state lives in its [ModuleBrowserAction], so a module that leaves the list
/// takes its failed-open message with it. Needs the Stube theme above it.
class ModuleBrowserRow extends StatelessWidget {
  /// Creates the row for [module] on the signed-in server at [serverOrigin].
  const ModuleBrowserRow({
    required this.module,
    required this.serverOrigin,
    required this.mode,
    required this.shareAction,
    this.openInHub,
    required this.openInBrowser,
    super.key,
  });

  /// The module as the server returned it.
  final ModuleItem module;

  /// The signed-in server's origin; the link stays on it.
  final Uri serverOrigin;

  /// How the app runs the module.
  final ModuleHostMode mode;

  /// Builds the share button for a safe address.
  final Widget Function(Uri) shareAction;

  /// Returns to the running tab when one is available.
  final VoidCallback? openInHub;

  /// Opens the link in the platform browser.
  final ModuleBrowserLauncher openInBrowser;

  static bool _canOpenInHub(ModuleItem module, ModuleHostMode mode) =>
      mode != ModuleHostMode.browser && moduleDestination(module) != null;

  /// The name the module's navigation entry gives it, which the list repeats while the
  /// module is off, or its id.
  /// Its name in the language of the screen around [context], when that is given.
  static String nameOf(ModuleItem module, [BuildContext? context]) =>
      moduleName(
        module,
        language: context == null
            ? null
            : StubeTranslated.languageOf(context).tag,
      ) ??
      module.id;

  static String _iconOf(ModuleItem module) =>
      moduleDestination(module)?.icon ??
      switch (module.protocols) {
        ['caldav'] => 'calendar',
        ['carddav'] => 'contacts',
        _ => StubeIcon.fallback,
      };

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final says = HubTexts.ofScreen(context);
    final name = nameOf(module, context);
    final destination = moduleDestination(module);
    final url = moduleAppUrl(serverOrigin, module.id);
    final platform = Theme.of(context).platform;
    final shortcut =
        (platform == TargetPlatform.iOS ||
                platform == TargetPlatform.android) &&
            module.enabled &&
            destination != null &&
            url != null
        ? PrivateLink.shortcut(url)
        : null;
    return Padding(
      padding: EdgeInsets.symmetric(
        horizontal: tokens.space4,
        vertical: tokens.space2,
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: <Widget>[
          _ModuleRowHeader(
            icon: _iconOf(module),
            name: name,
            details: <String>[
              says.appDetails(mode.label(says), module.version),
              if (url != null) url.toString(),
            ],
          ),
          Wrap(
            children: [
              if (openInHub != null && _canOpenInHub(module, mode))
                TextButton(
                  onPressed: openInHub,
                  child: Semantics(
                    label: says.openAppInHub(name),
                    excludeSemantics: true,
                    child: Text(says.openInHub),
                  ),
                ),
              if (url != null)
                CopyAddressButton(address: url.toString(), appName: name),
              if (url != null) shareAction(url),
              ModuleBrowserAction(
                module: module,
                serverOrigin: serverOrigin,
                openInBrowser: openInBrowser,
              ),
              if (shortcut != null)
                CopyAddressButton.shortcut(address: shortcut, appName: name),
            ],
          ),
        ],
      ),
    );
  }
}

/// The destination page of a module the app cannot host yet: its icon and name, the server it is
/// on, one sentence that the browser signs in on its own, and a prominent "Open in browser".
///
/// It shows only what the app read: [module], [serverName] and [serverOrigin]. The version, how
/// the app runs the module and the full address are in Settings → Modules, on the module's
/// [ModuleBrowserRow]. Needs the Stube theme above it.
class ModuleBrowserLanding extends StatefulWidget {
  /// Creates the landing for [module] on the server named [serverName] at [serverOrigin].
  const ModuleBrowserLanding({
    required this.module,
    required this.serverName,
    required this.serverOrigin,
    required this.openInBrowser,
    this.path = '',
    this.notice,
    super.key,
  });

  /// The module as the server returned it.
  final ModuleItem module;

  /// The page inside the module to open; empty for its start.
  final String path;

  /// Why the app does not run the module itself, when the page replaces a hosted one.
  final String? notice;

  /// The server's own name; empty when it has none.
  final String serverName;

  /// The signed-in server's origin; the link stays on it.
  final Uri serverOrigin;

  /// Opens the link in the platform browser.
  final ModuleBrowserLauncher openInBrowser;

  @override
  State<ModuleBrowserLanding> createState() => _ModuleBrowserLandingState();
}

class _ModuleBrowserLandingState extends State<ModuleBrowserLanding>
    with AddressSharing {
  /// The widest the page's text and action grow, so a wide window stays readable.
  static const double _maxWidth = 480;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final tokens = theme.extension<StubeTokens>()!;
    final quiet = theme.textTheme.bodyMedium?.copyWith(
      color: theme.colorScheme.onSurfaceVariant,
    );
    final module = widget.module;
    final serverOrigin = widget.serverOrigin;
    final notice = widget.notice;
    final says = HubTexts.ofScreen(context);
    final appName = ModuleBrowserRow.nameOf(module, context);
    final address = module.enabled
        ? moduleAppUrl(serverOrigin, module.id)?.toString()
        : null;
    final name = widget.serverName.trim();
    final host = canonicalOrigin(serverOrigin).authority;
    return Center(
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: _maxWidth),
        child: StubeEmptyState(
          title: appName,
          icon: moduleDestination(module)?.icon ?? StubeIcon.fallback,
          description: notice == null
              ? says.opensInBrowser
              : '$notice ${says.itOpensInBrowser}',
          action: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: <Widget>[
              MergeSemantics(
                child: Column(
                  children: <Widget>[
                    if (name.isNotEmpty)
                      Text(
                        name,
                        style: theme.textTheme.titleSmall,
                        textAlign: TextAlign.center,
                      ),
                    Text(host, style: quiet, textAlign: TextAlign.center),
                  ],
                ),
              ),
              SizedBox(height: tokens.space4),
              ModuleBrowserAction(
                module: module,
                serverOrigin: serverOrigin,
                openInBrowser: widget.openInBrowser,
                path: widget.path,
                variant: ModuleBrowserActionVariant.primary,
              ),
              SizedBox(height: tokens.space4),
              if (address != null) ...[
                Wrap(
                  alignment: WrapAlignment.center,
                  children: [
                    CopyAddressButton(address: address, appName: appName),
                    shareAddressButton(address, appName: appName),
                  ],
                ),
                ?shareError(address),
                SizedBox(height: tokens.space4),
              ],
              StubeMessageBlock.info(message: says.browserIsSeparate),
            ],
          ),
        ),
      ),
    );
  }
}

/// The icon, name and quiet detail lines that head a module's row.
class _ModuleRowHeader extends StatelessWidget {
  const _ModuleRowHeader({
    required this.icon,
    required this.name,
    required this.details,
  });

  final String icon;
  final String name;
  final List<String> details;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final quiet = theme.textTheme.bodySmall?.copyWith(
      color: theme.colorScheme.onSurfaceVariant,
    );
    return MergeSemantics(
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: <Widget>[
          StubeIcon(icon),
          SizedBox(width: theme.extension<StubeTokens>()!.space3),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: <Widget>[
                Text(name, style: theme.textTheme.titleMedium),
                for (final detail in details) Text(detail, style: quiet),
              ],
            ),
          ),
        ],
      ),
    );
  }
}

/// A module the household has off, with the action that turns it on. It has no surface yet; a
/// server that sends no name has its id stand in. Needs the Stube theme above it.
class _OffModuleRow extends StatefulWidget {
  const _OffModuleRow({required this.module, required this.turnOn, super.key});

  final ModuleItem module;
  final Future<void> Function(ModuleItem module) turnOn;

  @override
  State<_OffModuleRow> createState() => _OffModuleRowState();
}

class _OffModuleRowState extends State<_OffModuleRow> {
  bool _busy = false;
  String? _error;

  String get _name {
    final language = StubeTranslated.languageOf(context).tag;
    final name = moduleName(widget.module, language: language);
    if (name != null) return name;
    final id = widget.module.id;
    return '${id[0].toUpperCase()}${id.substring(1)}';
  }

  Future<void> _turnOn() async {
    setState(() {
      _busy = true;
      _error = null;
    });
    String? error;
    try {
      await widget.turnOn(widget.module);
    } on Object catch (problem) {
      if (!mounted) return;
      final says = HubTexts.ofScreen(context);
      error = switch (problem is StubeProblem ? problem.status : null) {
        403 => says.turnOnDenied(_name),
        409 => says.turnOnWaits(_name),
        _ => says.turnOnFailed(_name),
      };
    }
    if (!mounted) return;
    setState(() {
      _busy = false;
      _error = error;
    });
  }

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final error = _error;
    final says = HubTexts.ofScreen(context);
    return Padding(
      padding: EdgeInsets.symmetric(
        horizontal: tokens.space4,
        vertical: tokens.space2,
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: <Widget>[
          _ModuleRowHeader(
            icon: ModuleBrowserRow._iconOf(widget.module),
            name: _name,
            details: <String>[says.offForHousehold],
          ),
          TextButton(
            onPressed: _busy ? null : _turnOn,
            child: Semantics(
              label: says.turnOnApp(_name),
              excludeSemantics: true,
              child: Text(says.turnOn),
            ),
          ),
          if (error != null)
            Semantics(
              liveRegion: true,
              child: StubeMessageBlock.error(message: error),
            ),
        ],
      ),
    );
  }
}

/// Settings → Modules (mobile-apps design D10, guideline 4.7.4): every enabled module, as a
/// [ModuleBrowserRow], and for a person who may manage them the modules that are off.
///
/// [modules] is the household's module list from `GET /household/modules`, which names a module
/// that is off only to such a person. It is listed when [turnOn] is given. An enabled module
/// without a navigation entry is listed by its id. [hostModeOf] states
/// what the app can actually do for each module, so the index never claims native or web support
/// the app lacks. Needs the Stube theme above it.
class ModulesIndex extends StatefulWidget {
  /// Creates the index for the signed-in server at [serverOrigin].
  const ModulesIndex({
    required this.modules,
    required this.serverOrigin,
    required this.hostModeOf,
    this.openInHub,
    this.openInBrowser = openInPlatformBrowser,
    this.turnOn,
    super.key,
  });

  /// The household's modules as the server returned them.
  final List<ModuleItem> modules;

  /// The signed-in server's origin; links stay on it.
  final Uri serverOrigin;

  /// How the app runs a module.
  final ModuleHostMode Function(ModuleItem module) hostModeOf;

  /// Selects a running module without opening a browser.
  final ValueChanged<ModuleItem>? openInHub;

  /// Opens a link in the platform browser; a test passes a fake.
  final ModuleBrowserLauncher openInBrowser;

  /// Turns a module on for the household, throwing a [StubeProblem] when it cannot.
  final Future<void> Function(ModuleItem module)? turnOn;

  @override
  State<ModulesIndex> createState() => _ModulesIndexState();
}

class _ModulesIndexState extends State<ModulesIndex> with AddressSharing {
  final _filter = TextEditingController();

  @override
  void dispose() {
    _filter.dispose();
    super.dispose();
  }

  /// False for a module without a name and a protocol: it has nothing a member could use yet, so
  /// turning it on is not offered (web Admin → Apps leaves it out too).
  static bool _isOffered(ModuleItem module) =>
      moduleName(module) != null || module.protocols.isNotEmpty;

  Widget _shareAction(Uri url, ModuleItem module) => Column(
    mainAxisSize: MainAxisSize.min,
    children: [
      shareAddressButton(
        url.toString(),
        appName: ModuleBrowserRow.nameOf(module, context),
      ),
      ?shareError(url.toString()),
    ],
  );

  @override
  Widget build(BuildContext context) {
    final turnOn = widget.turnOn;
    final says = HubTexts.ofScreen(context);
    String nameOf(ModuleItem module) =>
        ModuleBrowserRow.nameOf(module, context);
    final rows =
        widget.modules
            .where(
              (module) =>
                  module.enabled || (turnOn != null && _isOffered(module)),
            )
            .toList()
          ..sort((a, b) {
            if (a.enabled != b.enabled) return a.enabled ? -1 : 1;
            final byName = nameOf(a)
                .toLowerCase()
                .compareTo(nameOf(b).toLowerCase());
            return byName != 0 ? byName : a.id.compareTo(b.id);
          });
    if (rows.isEmpty) {
      return StubeEmptyState(
        title: says.noAppsOn,
        description: says.noAppsOnMeaning,
        icon: 'grid',
      );
    }
    final query = _filter.text.trim().toLowerCase();
    final matches = rows
        .where(
          (module) =>
              nameOf(module).toLowerCase().contains(query) ||
              module.id.toLowerCase().contains(query),
        )
        .toList();
    final open = widget.openInHub;
    final target = query.isNotEmpty && matches.length == 1
        ? matches.single
        : null;
    final canSubmit =
        target != null &&
        target.enabled &&
        ModuleBrowserRow._canOpenInHub(target, widget.hostModeOf(target));
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    return StubeFilterField.withEscape(
      controller: _filter,
      onChanged: () => setState(() {}),
      child: StubeReadableList(
        children: <Widget>[
          if (rows.length > 1 || _filter.text.isNotEmpty)
            Padding(
              padding: EdgeInsets.all(tokens.space4),
              child: StubeFilterField(
                controller: _filter,
                label: says.filterApps,
                onSubmitted: canSubmit && open != null
                    ? (value) {
                        if (value.trim().toLowerCase() == query) open(target);
                      }
                    : null,
                clearTooltip: says.clearAppFilter,
                onChanged: () => setState(() {}),
              ),
            ),
          if (matches.isEmpty)
            Padding(
              padding: EdgeInsets.all(tokens.space4),
              child: Semantics(
                liveRegion: true,
                child: Text(says.noMatchingApps),
              ),
            ),
          for (final module in matches)
            if (!module.enabled)
              _OffModuleRow(
                key: ValueKey<String>(module.id),
                module: module,
                turnOn: turnOn!,
              )
            else
              ModuleBrowserRow(
                key: ValueKey<String>(module.id),
                module: module,
                serverOrigin: widget.serverOrigin,
                shareAction: (url) => _shareAction(url, module),
                mode: widget.hostModeOf(module),
                openInHub: widget.openInHub == null
                    ? null
                    : () => widget.openInHub!(module),
                openInBrowser: widget.openInBrowser,
              ),
        ],
      ),
    );
  }
}
