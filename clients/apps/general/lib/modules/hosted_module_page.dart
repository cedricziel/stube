import 'dart:async';

import 'package:flutter/foundation.dart' show defaultTargetPlatform;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_module/module_web_view.dart';
import 'package:stube_ui/stube_ui.dart';

import '../modules_index.dart';
import '../texts/hub_texts.dart';
import 'module_status_page.dart';
import 'web_module_mount.dart';

/// A module's destination when the app runs it as web content (mobile-apps task 25.5): the
/// module's webview once it mounted, and the app's own state page until then.
///
/// [mount] owns the host and everything that must end with the session; this page only draws it
/// and tells it the theme. It never draws a module the mount has not confirmed, and the only
/// browser fallback it offers is for a module that cannot run here or a load that failed, never
/// for a denial or a mismatched web session. Needs the Stube theme above it.
class HostedModulePage extends StatefulWidget {
  /// Draws [mount] for [module] on the server named [serverName] at [serverOrigin].
  const HostedModulePage({
    required this.mount,
    required this.module,
    required this.serverName,
    required this.serverOrigin,
    required this.openInBrowser,
    required this.holdsReadScope,
    required this.onSignInAgain,
    this.refused = false,
    super.key,
  });

  /// What owns the module's host.
  final WebModuleMount mount;

  /// The module as the server returned it.
  final ModuleItem module;

  /// The server's own name; empty when it has none.
  final String serverName;

  /// The signed-in server's origin; the browser link stays on it.
  final Uri serverOrigin;

  /// Opens the browser link.
  final ModuleBrowserLauncher openInBrowser;

  /// Whether the sign-in asked to read [module]. One that did not is older than the module.
  final bool Function() holdsReadScope;

  /// Starts sign-in again.
  final VoidCallback onSignInAgain;

  /// The server refused the sign-in although it has not ended: the shell offers to sign in again.
  final bool refused;

  @override
  State<HostedModulePage> createState() => _HostedModulePageState();
}

class _HostedModulePageState extends State<HostedModulePage> {
  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _begin();
  }

  @override
  void didUpdateWidget(HostedModulePage old) {
    super.didUpdateWidget(old);
    if (!identical(old.mount, widget.mount)) _begin();
  }

  void _begin() {
    final theme = Theme.of(context);
    widget.mount.updateTheme(
      HostTheme(
        scheme: theme.brightness == Brightness.dark ? 'dark' : 'light',
        contrast: MediaQuery.highContrastOf(context) ? 'more' : 'normal',
        reducedMotion: MediaQuery.disableAnimationsOf(context),
        // Nobody has looked yet at what the web view of Android does with the text size itself.
        textScale: defaultTargetPlatform == TargetPlatform.iOS
            ? MediaQuery.textScalerOf(context).scale(16) / 16
            : 1,
      ),
    );
    widget.mount.updateLocale(StubeLanguageScope.tagOf(context));
    unawaited(widget.mount.start());
  }

  String get _name => ModuleBrowserRow.nameOf(widget.module, context);

  HubTexts get _says => HubTexts.ofScreen(context);

  Widget _browser() => ModuleBrowserAction(
    module: widget.module,
    serverOrigin: widget.serverOrigin,
    openInBrowser: widget.openInBrowser,
  );

  Widget _page({
    required String title,
    required String description,
    String icon = 'error',
    List<Widget> actions = const <Widget>[],
  }) => ModuleStatusPage(
    title: title,
    description: description,
    icon: icon,
    actions: actions,
  );

  Widget _tryAgain(VoidCallback? onPressed) =>
      ModuleTryAgain(onPressed: onPressed);

  Widget _signInPage(String description) => ModulePageSurface(
    child: _page(
      title: _says.signInOnceMore,
      description: description,
      actions: <Widget>[
        FilledButton(
          onPressed: widget.onSignInAgain,
          style: touchTarget(),
          child: Text(_says.signInOnceMore),
        ),
      ],
    ),
  );

  Widget _status(
    BuildContext context,
    ModuleWebViewState state,
    String? failureCode,
    VoidCallback? retry,
  ) {
    final mount = widget.mount;
    switch (state) {
      case ModuleWebViewState.idle:
      case ModuleWebViewState.loading:
      case ModuleWebViewState.mounted:
        return ModulePageSurface(
          child: StubeLoading(label: _says.openingApp(_name)),
        );
      case ModuleWebViewState.failed:
        final mismatch =
            failureCode == 'session-mismatch' ||
            failureCode == 'session-unverified';
        return ModulePageSurface(
          child: _page(
            title: mismatch
                ? _says.appNotOpened(_name)
                : _says.appCannotOpen(_name),
            description: mismatch
                ? _says.webSignInDiffers
                : _says.checkConnection,
            actions: <Widget>[
              _tryAgain(retry == null ? null : () => unawaited(mount.retry())),
              if (!mismatch) _browser(),
            ],
          ),
        );
      case ModuleWebViewState.signInRequired:
        if (!widget.refused) {
          return _signInPage(_says.appSignInEnded(_name));
        }
        return ModulePageSurface(
          child: _page(
            title: _says.appCannotOpen(_name),
            description: refusedSignInDetail(context),
            actions: <Widget>[_tryAgain(() => unawaited(mount.retry()))],
          ),
        );
      case ModuleWebViewState.forbidden:
        if (!widget.holdsReadScope()) {
          return _signInPage(_says.appAddedLater(_name));
        }
        return ModulePageSurface(
          child: _page(
            title: _says.noAccess(_name),
            description: _says.noAccessMeaning(_name),
            actions: <Widget>[
              OutlinedButton(
                onPressed: () => unawaited(mount.restart()),
                style: touchTarget(),
                child: Text(_says.checkAgain),
              ),
            ],
          ),
        );
      case ModuleWebViewState.noBundle:
        return _landing(_says.appNotInHub(_name));
      case ModuleWebViewState.needsNewerApp:
        return _landing(_says.appNeedsUpdate(_name));
      case ModuleWebViewState.ended:
        return ModulePageSurface(
          child: _page(
            title: _says.appClosed(_name),
            description: _says.webSessionEnded,
            actions: <Widget>[_tryAgain(() => unawaited(mount.restart()))],
          ),
        );
    }
  }

  Widget _landing(String notice) => ModulePageSurface(
    child: ModuleBrowserLanding(
      module: widget.module,
      serverName: widget.serverName,
      serverOrigin: widget.serverOrigin,
      openInBrowser: widget.openInBrowser,
      notice: notice,
    ),
  );

  @override
  Widget build(BuildContext context) {
    final mount = widget.mount;
    return ListenableBuilder(
      listenable: mount,
      builder: (context, _) {
        final host = mount.host;
        final controller = mount.controller;
        if (mount.retired) return const SizedBox.shrink();
        switch (mount.phase) {
          case WebMountPhase.idle:
          case WebMountPhase.preparing:
            return StubeLoading(label: _says.openingApp(_name));
          case WebMountPhase.cleanupPending:
            return _page(
              title: _says.appNotOpened(_name),
              description: mount.webSession.pageOpen
                  ? _says.lastPageOpen
                  : _says.oldWebDataLeft,
              actions: <Widget>[_tryAgain(() => unawaited(mount.restart()))],
            );
          case WebMountPhase.unavailable:
            return _page(
              title: _says.appCannotOpen(_name),
              description: _says.noWebView,
              actions: <Widget>[
                _tryAgain(() => unawaited(mount.restart())),
                _browser(),
              ],
            );
          case WebMountPhase.hosted:
            if (host == null || controller == null) {
              return StubeLoading(label: _says.openingApp(_name));
            }
            return ModuleWebViewHostView(
              host: host,
              controller: controller,
              statusBuilder: _status,
            );
        }
      },
    );
  }
}
