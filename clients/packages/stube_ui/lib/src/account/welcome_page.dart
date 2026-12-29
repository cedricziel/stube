import 'package:material_ui/material_ui.dart';

import '../layout/stube_action_page.dart';
import '../texts/stube_texts.dart';
import '../theme/tokens.dart';

/// What a first launch shows: which app this is, and the ways in.
class WelcomePage extends StatelessWidget {
  /// Creates the page.
  const WelcomePage({
    required this.title,
    required this.line,
    required this.headingFocus,
    required this.onConnect,
    this.onInvitation,
    this.onGuestUpload,
    super.key,
  });

  /// The app's name.
  final String title;

  /// What the app is for, in one sentence.
  final String line;

  /// The focus of the heading, which takes it when the page appears.
  final FocusNode headingFocus;

  /// Goes to the address form.
  final VoidCallback onConnect;

  /// Goes to the invitation link; no such button when null.
  final VoidCallback? onInvitation;

  /// Opens a guest request; no such button when null.
  final VoidCallback? onGuestUpload;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final text = Theme.of(context).textTheme;
    final says = StubeTexts.of(context);
    return StubeActionPage(
      body: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          const _Doorway(),
          SizedBox(height: tokens.space8),
          Focus(
            focusNode: headingFocus,
            autofocus: true,
            child: Semantics(
              header: true,
              child: Text(title, style: text.headlineSmall),
            ),
          ),
          SizedBox(height: tokens.space2),
          Text(line, style: text.bodyLarge),
        ],
      ),
      actions: <Widget>[
        FilledButton(
          onPressed: onConnect,
          child: Text(says.connectToYours, textAlign: TextAlign.center),
        ),
        if (onInvitation case final invited?)
          OutlinedButton(
            // The action page sizes only filled and text buttons.
            style: OutlinedButton.styleFrom(
              minimumSize: Size.fromHeight(tokens.controlLg),
              tapTargetSize: MaterialTapTargetSize.padded,
            ),
            onPressed: invited,
            child: Text(says.haveInvitation, textAlign: TextAlign.center),
          ),
        if (onGuestUpload case final open?)
          TextButton(
            onPressed: open,
            child: Text(says.sendAsGuest, textAlign: TextAlign.center),
          ),
      ],
    );
  }
}

/// A lit, arched doorway under a sun, drawn from the theme. It says nothing a reader needs.
class _Doorway extends StatelessWidget {
  const _Doorway();

  @override
  Widget build(BuildContext context) {
    final colors = Theme.of(context).colorScheme;
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final door = tokens.space16;
    // Warm light in both themes: dark's container tone would read as a shut door.
    final light = colors.brightness == Brightness.dark
        ? Color.lerp(colors.onSecondaryContainer, colors.onSurface, 0.5)!
        : colors.secondaryContainer;
    Widget arch(Color color, double width, double height, {Key? key}) =>
        Container(
          key: key,
          width: width,
          height: height,
          decoration: BoxDecoration(
            color: color,
            borderRadius: BorderRadius.vertical(
              top: Radius.circular(width / 2),
            ),
          ),
        );
    return ExcludeSemantics(
      child: Container(
        height: door * 3,
        clipBehavior: Clip.antiAlias,
        decoration: BoxDecoration(
          color: colors.primaryContainer,
          borderRadius: BorderRadius.circular(tokens.radiusXl),
        ),
        child: Stack(
          alignment: Alignment.bottomCenter,
          children: <Widget>[
            Positioned(
              top: tokens.space6,
              right: tokens.space8,
              child: Container(
                width: tokens.space10,
                height: tokens.space10,
                decoration: BoxDecoration(
                  color: colors.secondary,
                  shape: BoxShape.circle,
                ),
              ),
            ),
            Padding(
              padding: EdgeInsets.only(bottom: tokens.space3),
              child: arch(colors.primary, door * 1.5, door * 2.25),
            ),
            Padding(
              padding: EdgeInsets.only(bottom: tokens.space3),
              child: arch(
                light,
                door,
                door * 1.75,
                key: const ValueKey('doorway-light'),
              ),
            ),
            Container(height: tokens.space3, color: colors.outlineVariant),
          ],
        ),
      ),
    );
  }
}
