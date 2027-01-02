import 'dart:async';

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
  browser,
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

/// Opens the link of one app in the platform browser, one attempt at a time, and knows whether
/// the last one failed. A failure is forgotten when the link changes (mobile-apps D10).
mixin _BrowserOpening<T extends StatefulWidget> on State<T> {
  bool _opening = false;
  Uri? _failedAt;

  /// Whether [url] could not be opened the last time.
  bool failed(Uri url) => _failedAt == url;

  Future<void> openWith(ModuleBrowserLauncher launch, Uri url) async {
    if (_opening) return;
    setState(() {
      _opening = true;
      _failedAt = null;
    });
    var opened = false;
    try {
      opened = await launch(url);
    } on Object {
      opened = false;
    }
    if (!mounted) return;
    setState(() {
      _opening = false;
      _failedAt = opened ? null : url;
    });
  }

  /// Says that the browser did not open [name] and offers [retry].
  List<Widget> failure(String name, VoidCallback? retry) {
    final says = HubTexts.ofScreen(context);
    return [
      Semantics(
        liveRegion: true,
        child: StubeMessageBlock.error(message: says.notOpenedInBrowser(name)),
      ),
      TextButton(
        onPressed: retry,
        style: touchTarget(),
        child: Semantics(
          label: says.tryAgainWith(name),
          excludeSemantics: true,
          child: Text(says.tryAgain),
        ),
      ),
    ];
  }
}

/// How [ModuleBrowserAction] looks: a quiet text action beside another one, or the one prominent
/// action of a page.
enum ModuleBrowserActionVariant {
  /// A text button, for a page with a more important one.
  quiet,

  /// A filled button, for a page whose purpose is to open the module.
  primary,
}

/// "Open in browser" on a page about one module, with a failed attempt and Try again.
///
/// It offers nothing when [serverOrigin] or the module id cannot be linked safely. Needs the Stube
/// theme above it.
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

class _ModuleBrowserActionState extends State<ModuleBrowserAction>
    with _BrowserOpening {
  @override
  Widget build(BuildContext context) {
    final url = moduleAppUrl(
      widget.serverOrigin,
      widget.module.id,
      widget.path,
    );
    if (url == null) return const SizedBox.shrink();
    final says = HubTexts.ofScreen(context);
    final name = ModuleBrowserRow.nameOf(widget.module, context);
    final onPressed = _opening
        ? null
        : () => openWith(widget.openInBrowser, url);
    final words = Semantics(
      label: says.openAppInBrowser(name),
      excludeSemantics: true,
      child: Text(says.openInBrowser),
    );
    return Column(
      crossAxisAlignment: StubeScaffold.isWide(context)
          ? CrossAxisAlignment.center
          : CrossAxisAlignment.stretch,
      children: <Widget>[
        switch (widget.variant) {
          ModuleBrowserActionVariant.primary => FilledButton(
            onPressed: onPressed,
            style: touchTarget(),
            child: words,
          ),
          ModuleBrowserActionVariant.quiet => TextButton(
            onPressed: onPressed,
            style: touchTarget(),
            child: words,
          ),
        },
        if (failed(url)) ...failure(name, onPressed),
      ],
    );
  }
}

/// One app in Settings → Apps (mobile-apps D10): a tap opens it in Hub, or in the browser where
/// Hub has no page for it, which the row then says. The other ways to its address are in the menu
/// "…". Needs the Stube theme above it.
class ModuleBrowserRow extends StatefulWidget {
  /// Creates the row for [module] on the signed-in server at [serverOrigin].
  const ModuleBrowserRow({
    required this.module,
    required this.serverOrigin,
    required this.share,
    this.shareError,
    this.openInHub,
    required this.openInBrowser,
    super.key,
  });

  /// The module as the server returned it.
  final ModuleItem module;

  /// The signed-in server's origin; the link stays on it.
  final Uri serverOrigin;

  /// Shares the address, with the sheet anchored to the given button.
  final void Function(BuildContext button, Uri url) share;

  /// Says that the address could not be shared.
  final Widget? shareError;

  /// Opens the app's tab, or null when Hub has no page for it.
  final VoidCallback? openInHub;

  /// Opens the link in the platform browser.
  final ModuleBrowserLauncher openInBrowser;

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
  State<ModuleBrowserRow> createState() => _ModuleBrowserRowState();
}

class _ModuleBrowserRowState extends State<ModuleBrowserRow>
    with _BrowserOpening {
  final _more = GlobalKey();

  @override
  Widget build(BuildContext context) {
    final module = widget.module;
    final says = HubTexts.ofScreen(context);
    final name = ModuleBrowserRow.nameOf(module, context);
    final url = moduleAppUrl(widget.serverOrigin, module.id);
    final inHub = widget.openInHub;
    void browse() => unawaited(openWith(widget.openInBrowser, url!));
    final phone = switch (Theme.of(context).platform) {
      TargetPlatform.iOS || TargetPlatform.android => true,
      _ => false,
    };
    final shortcut =
        phone &&
            module.enabled &&
            moduleDestination(module) != null &&
            url != null
        ? PrivateLink.shortcut(url)
        : null;
    final actions = <StubeMenuAction>[
      if (url != null) ...[
        StubeMenuAction(label: says.openInBrowser, onSelected: browse),
        StubeMenuAction(
          label: says.copyLink,
          onSelected: () => CopyAddressButton.copyAddress(
            context,
            url.toString(),
            appName: name,
          ),
        ),
        StubeMenuAction(
          label: says.shareLink,
          onSelected: () => widget.share(_more.currentContext!, url),
        ),
      ],
      if (shortcut != null)
        StubeMenuAction(
          label: says.copyShortcut,
          onSelected: () =>
              CopyAddressButton.copyAddress(context, shortcut, shortcut: true),
        ),
    ];
    final failedHere = url != null && failed(url);
    return _AppRow(
      icon: ModuleBrowserRow._iconOf(module),
      name: name,
      detail: inHub == null && url != null ? says.rowOpensInBrowser : null,
      onTap: inHub ?? (url == null || _opening ? null : browse),
      actions: actions,
      trailing: actions.isEmpty
          ? null
          : PopupMenuButton<VoidCallback>(
              key: _more,
              icon: const StubeIcon('more'),
              tooltip: says.actionsForApp(name),
              onSelected: (chosen) => chosen(),
              itemBuilder: (_) => [
                for (final action in actions)
                  PopupMenuItem(
                    value: action.onSelected,
                    child: Text(action.label),
                  ),
              ],
            ),
      below: [
        if (failedHere) ...failure(name, _opening ? null : browse),
        ?widget.shareError,
      ],
    );
  }
}

/// The destination page of a module the app cannot host yet: its icon and name, the server it is
/// on, one sentence that the browser signs in on its own, and a prominent "Open in browser".
///
/// It shows only what the app read: [module], [serverName] and [serverOrigin]. Needs the Stube
/// theme above it.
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

/// One app: its icon, its name, at most one line below it, and what stands at its end.
class _AppRow extends StatelessWidget {
  const _AppRow({
    required this.icon,
    required this.name,
    this.detail,
    this.onTap,
    this.actions = const [],
    this.trailing,
    this.below = const [],
  });

  final String icon;
  final String name;
  final String? detail;
  final VoidCallback? onTap;

  /// What a right click or a press and hold offers, the same as the menu at the end.
  final List<StubeMenuAction> actions;
  final Widget? trailing;

  /// What is said under the row, such as that the browser did not open.
  final List<Widget> below;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final detail = this.detail;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: <Widget>[
        StubeItemMenu(
          label: HubTexts.ofScreen(context).actionsForApp(name),
          actions: () => actions,
          hold: true,
          controls: true,
          child: ListTile(
            leading: StubeIcon(icon),
            title: Text(name),
            subtitle: detail == null ? null : Text(detail),
            contentPadding: EdgeInsetsDirectional.only(
              start: tokens.space4,
              end: tokens.space1,
            ),
            onTap: onTap,
            trailing: trailing,
          ),
        ),
        if (below.isNotEmpty)
          Padding(
            padding: EdgeInsets.symmetric(horizontal: tokens.space4),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: below,
            ),
          ),
      ],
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
    final error = _error;
    final says = HubTexts.ofScreen(context);
    final button = TextButton(
      onPressed: _busy ? null : _turnOn,
      child: Semantics(
        label: says.turnOnApp(_name),
        excludeSemantics: true,
        child: Text(says.turnOn),
      ),
    );
    // At large text the words need the room of the button.
    final large = stubeLargeText(context);
    return _AppRow(
      icon: ModuleBrowserRow._iconOf(widget.module),
      name: _name,
      detail: says.offForHousehold,
      trailing: large ? null : button,
      below: [
        if (large) button,
        if (error != null)
          Semantics(
            liveRegion: true,
            child: StubeMessageBlock.error(message: error),
          ),
      ],
    );
  }
}

/// Settings → Apps (mobile-apps design D10, guideline 4.7.4): every enabled module, as a
/// [ModuleBrowserRow], and for a person who may manage them the modules that are off.
///
/// [modules] is the household's module list from `GET /household/modules`, which names a module
/// that is off only to such a person. It is listed when [turnOn] is given. An enabled module
/// without a navigation entry is listed by its id. [opensInHub] states what the app can do for
/// each module, so a row never promises a page that Hub lacks. Needs the Stube theme above it.
class ModulesIndex extends StatefulWidget {
  /// Creates the index for the signed-in server at [serverOrigin].
  const ModulesIndex({
    required this.modules,
    required this.serverOrigin,
    required this.opensInHub,
    this.openInHub,
    this.openInBrowser = openInPlatformBrowser,
    this.turnOn,
    super.key,
  });

  /// The household's modules as the server returned them.
  final List<ModuleItem> modules;

  /// The signed-in server's origin; links stay on it.
  final Uri serverOrigin;

  /// Whether Hub has a page for a module, which is asked only for one with a tab.
  final bool Function(ModuleItem module) opensInHub;

  /// Shows the tab of a module. Without it every app opens in the browser.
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
    bool inHub(ModuleItem module) =>
        moduleDestination(module) != null && widget.opensInHub(module);
    final target = query.isNotEmpty && matches.length == 1
        ? matches.single
        : null;
    final canSubmit = target != null && target.enabled && inHub(target);
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    return StubeFilterField.withEscape(
      controller: _filter,
      onChanged: () => setState(() {}),
      child: ListView(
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
                share: (button, url) =>
                    unawaited(shareAddress(button, url.toString())),
                shareError: switch (moduleAppUrl(
                  widget.serverOrigin,
                  module.id,
                )) {
                  final url? => shareError(url.toString()),
                  null => null,
                },
                openInHub: open != null && inHub(module)
                    ? () => open(module)
                    : null,
                openInBrowser: widget.openInBrowser,
              ),
        ],
      ),
    );
  }
}
