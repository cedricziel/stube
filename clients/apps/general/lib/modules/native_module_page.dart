import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart' hide ModuleInfo;
import 'package:stube_module/stube_module.dart' as host;
import 'package:stube_ui/stube_ui.dart';

import '../dynamic_apps.dart';
import '../modules_index.dart';
import '../texts/hub_texts.dart';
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
    this.refused = false,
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

  /// The server refused the sign-in although it has not ended: the shell offers to sign in again.
  final bool refused;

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

  String get _name => ModuleBrowserRow.nameOf(widget.module, context);

  HubTexts get _says => HubTexts.ofScreen(context);

  // Of the apps inside Hub, only Tasks and Tables are translated at mount level;
  // Photos marks its own translated pages.
  Widget _inItsLanguage(Widget page) =>
      const {'tasks', 'tables'}.contains(widget.module.id)
      ? page
      : StubeUntranslated(child: page);

  Widget _signInPage(String description) =>
      _page(_says.signInOnceMore, description, [
        FilledButton(
          onPressed: widget.onSignInAgain,
          style: touchTarget(),
          child: Text(_says.signInOnceMore),
        ),
      ]);

  Widget _browser(String path) => ModuleBrowserAction(
    module: widget.module,
    serverOrigin: widget.serverOrigin,
    openInBrowser: widget.openInBrowser,
    path: path,
  );

  Widget _page(String title, String description, List<Widget> actions) =>
      ModulePageSurface(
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
            return StubeLoading(label: _says.openingApp(_name));
          case NativeMountPhase.ready:
            return ModulePageSurface(
              child: _inItsLanguage(
                Builder(
                  builder: (context) =>
                      mount.buildPage(context) ?? const SizedBox.shrink(),
                ),
              ),
            );
          case NativeMountPhase.denied:
            if (!mount.session.tokens.hasScope('${widget.module.id}:read')) {
              return _signInPage(_says.appAddedLater(_name));
            }
            return _page(_says.noAccess(_name), _says.noAccessMeaning(_name), [
              OutlinedButton(
                onPressed: again,
                style: touchTarget(),
                child: Text(_says.checkAgain),
              ),
            ]);
          case NativeMountPhase.unavailable:
            final dynamicTarget = isDynamicAppPath(mount.pendingPath);
            return _page(_says.appCannotOpen(_name), _says.checkConnection, [
              ModuleTryAgain(onPressed: again),
              if (!dynamicTarget) _browser(mount.pendingPath),
            ]);
          case NativeMountPhase.signInAgain:
            return widget.refused
                ? _page(
                    _says.appCannotOpen(_name),
                    refusedSignInDetail(context),
                    [ModuleTryAgain(onPressed: again)],
                  )
                : _signInPage(_says.appSignInEnded(_name));
          case NativeMountPhase.mismatch:
            return _page(_says.appNotOpened(_name), _says.answerDiffers, [
              ModuleTryAgain(onPressed: again),
            ]);
          case NativeMountPhase.browser:
            if (isDynamicAppPath(mount.pendingPath)) {
              return _page(_says.appCannotOpen(_name), _says.checkConnection, [
                ModuleTryAgain(onPressed: again),
              ]);
            }
            return ModulePageSurface(
              child: ModuleBrowserLanding(
                module: widget.module,
                serverName: widget.serverName,
                serverOrigin: widget.serverOrigin,
                openInBrowser: widget.openInBrowser,
                path: mount.pendingPath,
                notice: mount.offered
                    ? _says.appNotInHub(_name)
                    : _says.appNotOffered(_name),
              ),
            );
        }
      },
    );
  }
}
