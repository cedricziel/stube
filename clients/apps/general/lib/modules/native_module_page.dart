import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart' hide ModuleInfo;
import 'package:stube_module/stube_module.dart' as host;
import 'package:stube_ui/stube_ui.dart';

import '../modules_index.dart';
import 'module_status_page.dart';
import 'native_module_mount.dart';

/// The destination of a module the app runs natively (mobile-apps task 25.8b, amendment A21).
///
/// While the mount is ready it is the module's own page; every other state is drawn from the
/// app's components, and a module the app cannot host natively keeps the browser landing.
class NativeModulePage extends StatefulWidget {
  /// Creates the page for [module] over [mount].
  const NativeModulePage({
    required this.mount,
    required this.module,
    required this.serverName,
    required this.serverOrigin,
    required this.openInBrowser,
    required this.onSignInAgain,
    super.key,
  });

  /// The mount whose state the page shows.
  final NativeModuleMount mount;

  /// The household's entry for the module.
  final ModuleItem module;

  /// The server's name, for the browser landing.
  final String serverName;

  /// The server's origin, for the browser landing.
  final Uri serverOrigin;

  /// Opens the module in the platform browser.
  final ModuleBrowserLauncher openInBrowser;

  /// Starts sign-in again.
  final VoidCallback onSignInAgain;

  @override
  State<NativeModulePage> createState() => _NativeModulePageState();
}

class _NativeModulePageState extends State<NativeModulePage> {
  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _begin();
  }

  @override
  void didUpdateWidget(NativeModulePage old) {
    super.didUpdateWidget(old);
    if (!identical(old.mount, widget.mount)) _begin();
  }

  void _begin() {
    final theme = Theme.of(context);
    widget.mount.updateTheme(
      host.ThemeState(
        scheme: theme.brightness == Brightness.dark
            ? host.ThemeScheme.dark
            : host.ThemeScheme.light,
        contrast: MediaQuery.highContrastOf(context)
            ? host.ThemeContrast.more
            : host.ThemeContrast.normal,
        reducedMotion: MediaQuery.disableAnimationsOf(context),
      ),
    );
    widget.mount.updateLocale(StubeLanguageScope.tagOf(context));
    unawaited(widget.mount.start());
  }

  String get _name => ModuleBrowserRow.nameOf(widget.module);

  Widget _browser() => ModuleBrowserAction(
    module: widget.module,
    serverOrigin: widget.serverOrigin,
    openInBrowser: widget.openInBrowser,
    path: widget.mount.pendingPath,
  );

  Widget _page(String title, String description, List<Widget> actions) =>
      Material(
        child: ModuleStatusPage(
          title: title,
          description: description,
          actions: actions,
        ),
      );

  @override
  Widget build(BuildContext context) {
    final mount = widget.mount;
    return ListenableBuilder(
      listenable: mount,
      builder: (context, _) {
        if (mount.retired) return const SizedBox.shrink();
        void again() => unawaited(mount.restart());
        switch (mount.phase) {
          case NativeMountPhase.idle:
          case NativeMountPhase.preparing:
            return StubeLoading(label: 'Opening $_name…');
          case NativeMountPhase.ready:
            return Material(
              child: mount.buildPage(context) ?? const SizedBox.shrink(),
            );
          case NativeMountPhase.denied:
            return _page(
              'No access to $_name',
              "You don't have access to $_name in this household. Ask a "
                  'household admin.',
              [
                OutlinedButton(
                  onPressed: again,
                  style: touchTarget(),
                  child: const Text('Check again'),
                ),
              ],
            );
          case NativeMountPhase.unavailable:
            return _page(
              "$_name couldn't be opened",
              'Check your connection and try again.',
              [ModuleTryAgain(onPressed: again), _browser()],
            );
          case NativeMountPhase.signInAgain:
            return _page('Sign in again', 'Your sign-in for $_name ended.', [
              FilledButton(
                onPressed: widget.onSignInAgain,
                style: touchTarget(),
                child: const Text('Sign in again'),
              ),
            ]);
          case NativeMountPhase.mismatch:
            return _page(
              "$_name wasn't opened",
              'The server answered for another account or household than the '
                  'one Hub is signed in to, so nothing was loaded.',
              [ModuleTryAgain(onPressed: again)],
            );
          case NativeMountPhase.browser:
            return Material(
              child: ModuleBrowserLanding(
                module: widget.module,
                serverName: widget.serverName,
                serverOrigin: widget.serverOrigin,
                openInBrowser: widget.openInBrowser,
                path: mount.pendingPath,
                notice: mount.notice,
              ),
            );
        }
      },
    );
  }
}
