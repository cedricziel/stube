import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import '../texts/hub_texts.dart';

/// The background of an app's page inside Hub. A [Material] without a color would take the
/// lighter one of cards and menus.
class ModulePageSurface extends StatelessWidget {
  /// Creates the background behind [child].
  const ModulePageSurface({required this.child, super.key});

  /// The page.
  final Widget child;

  @override
  Widget build(BuildContext context) =>
      Material(color: Theme.of(context).colorScheme.surface, child: child);
}

/// A module page that says one thing and offers [actions], one under the other (mobile-apps
/// design D10). Hosted and native modules draw their failure and denied states through it.
class ModuleStatusPage extends StatelessWidget {
  /// Creates the page.
  const ModuleStatusPage({
    required this.title,
    required this.description,
    this.icon = 'error',
    this.actions = const <Widget>[],
    super.key,
  });

  /// What happened.
  final String title;

  /// What the person can do about it.
  final String description;

  /// The shared icon's name.
  final String icon;

  /// The buttons, in order.
  final List<Widget> actions;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    return StubeReadable(
      child: StubeEmptyState(
        title: title,
        icon: icon,
        description: description,
        action: actions.isEmpty
            ? null
            : Column(
                crossAxisAlignment: StubeScaffold.isWide(context)
                    ? CrossAxisAlignment.center
                    : CrossAxisAlignment.stretch,
                children: <Widget>[
                  for (final action in actions) ...<Widget>[
                    action,
                    SizedBox(height: tokens.space2),
                  ],
                ],
              ),
      ),
    );
  }
}

/// What the shared words say about a refused sign-in, for a page under the banner that offers
/// to sign in again.
String refusedSignInDetail(BuildContext context) =>
    StubeTexts.ofScreen(context)
        .problem('urn:stube:problem:unauthenticated', title: '')
        .detail!;

/// The filled "Try again" button of a [ModuleStatusPage].
class ModuleTryAgain extends StatelessWidget {
  /// Creates the button.
  const ModuleTryAgain({required this.onPressed, this.label, super.key});

  /// What it does, or null to disable it.
  final VoidCallback? onPressed;

  /// Its text, or null for "Try again".
  final String? label;

  @override
  Widget build(BuildContext context) => FilledButton(
    onPressed: onPressed,
    style: touchTarget(),
    child: Text(
      label ?? HubTexts.ofScreen(context).tryAgain,
      textAlign: TextAlign.center,
    ),
  );
}
