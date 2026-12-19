import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_module/module_web_view.dart';
import 'package:stube_ui/stube_ui.dart';

import '../modules_index.dart';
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
    required this.onSignInAgain,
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

  /// Starts sign-in again.
  final VoidCallback onSignInAgain;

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
      ),
    );
    unawaited(widget.mount.start());
  }

  String get _name => ModuleBrowserRow.nameOf(widget.module);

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
  }) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    return StubeEmptyState(
      title: title,
      icon: icon,
      description: description,
      action: actions.isEmpty
          ? null
          : Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: <Widget>[
                for (final action in actions) ...<Widget>[
                  action,
                  SizedBox(height: tokens.space2),
                ],
              ],
            ),
    );
  }

  Widget _tryAgain(VoidCallback? onPressed) => FilledButton(
    onPressed: onPressed,
    style: touchTarget(),
    child: const Text('Try again'),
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
        return Material(child: StubeLoading(label: 'Opening $_name…'));
      case ModuleWebViewState.failed:
        final mismatch =
            failureCode == 'session-mismatch' ||
            failureCode == 'session-unverified';
        return Material(
          child: _page(
            title: mismatch
                ? "$_name wasn't opened"
                : "$_name couldn't be opened",
            description: mismatch
                ? 'The web sign-in on this phone belongs to another account or '
                      'household than Hub, so nothing was loaded.'
                : 'Check your connection and try again.',
            actions: <Widget>[
              _tryAgain(retry == null ? null : () => unawaited(mount.retry())),
              if (!mismatch) _browser(),
            ],
          ),
        );
      case ModuleWebViewState.signInRequired:
        return Material(
          child: _page(
            title: 'Sign in again',
            description: 'Your sign-in for $_name ended.',
            actions: <Widget>[
              FilledButton(
                onPressed: widget.onSignInAgain,
                style: touchTarget(),
                child: const Text('Sign in again'),
              ),
            ],
          ),
        );
      case ModuleWebViewState.forbidden:
        return Material(
          child: _page(
            title: 'No access to $_name',
            description:
                "You don't have access to $_name in this household. Ask a "
                'household admin.',
            actions: <Widget>[
              OutlinedButton(
                onPressed: () => unawaited(mount.restart()),
                style: touchTarget(),
                child: const Text('Check again'),
              ),
            ],
          ),
        );
      case ModuleWebViewState.noBundle:
        return _landing("$_name isn't available in the app on this server.");
      case ModuleWebViewState.needsNewerApp:
        return _landing('$_name needs a newer app.');
      case ModuleWebViewState.ended:
        return Material(
          child: _page(
            title: '$_name closed',
            description: 'Its web session ended.',
            actions: <Widget>[_tryAgain(() => unawaited(mount.restart()))],
          ),
        );
    }
  }

  Widget _landing(String notice) => Material(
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
            return StubeLoading(label: 'Opening $_name…');
          case WebMountPhase.cleanupPending:
            return _page(
              title: "$_name wasn't opened",
              description:
                  "Web sign-in data from before couldn't be removed from this "
                  'phone yet, so nothing was loaded.',
              actions: <Widget>[_tryAgain(() => unawaited(mount.restart()))],
            );
          case WebMountPhase.unavailable:
            return _page(
              title: "$_name couldn't be opened",
              description: "Hub couldn't start the web view.",
              actions: <Widget>[
                _tryAgain(() => unawaited(mount.restart())),
                _browser(),
              ],
            );
          case WebMountPhase.hosted:
            if (host == null || controller == null) {
              return StubeLoading(label: 'Opening $_name…');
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
