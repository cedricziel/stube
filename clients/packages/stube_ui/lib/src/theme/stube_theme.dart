import 'package:flutter/foundation.dart' show defaultTargetPlatform;
import 'package:material_ui/material_ui.dart';
import 'package:stube_tokens/stube_tokens.dart';

import '../stube_icon.dart';
import 'tokens.dart';

/// Builds the Day and Evening `ThemeData` from `stube_tokens` (mobile-apps design D6).
///
/// Nothing here invents a value: every colour, size and curve comes from the generated tokens,
/// so regenerating them changes both apps without a code change.
abstract final class StubeTheme {
  /// The Day theme, for the system's light mode.
  static ThemeData light() => _build(StubeColors.light, Brightness.light);

  /// The Evening theme, for the system's dark mode.
  static ThemeData dark() => _build(StubeColors.dark, Brightness.dark);

  static ThemeData _build(StubeColors colors, Brightness brightness) {
    final accent = Color(colors.accent);
    final scheme = ColorScheme(
      brightness: brightness,
      primary: accent,
      onPrimary: Color(colors.onAccent),
      primaryContainer: Color(colors.accentSoft),
      onPrimaryContainer: Color(colors.accentInk),
      secondary: Color(colors.glow),
      onSecondary: Color(colors.onGlow),
      secondaryContainer: Color(colors.glowSoft),
      onSecondaryContainer: Color(colors.glowInk),
      tertiary: Color(colors.info),
      onTertiary: Color(colors.surface),
      tertiaryContainer: Color(colors.infoSoft),
      onTertiaryContainer: Color(colors.info),
      error: Color(colors.danger),
      onError: Color(colors.onDanger),
      errorContainer: Color(colors.dangerSoft),
      onErrorContainer: Color(colors.danger),
      surface: Color(colors.surface),
      onSurface: Color(colors.ink),
      surfaceContainerLowest: Color(colors.surfaceRaised),
      surfaceContainerLow: Color(colors.surfaceSunken),
      surfaceContainerHigh: Color(colors.surfaceHover),
      surfaceContainerHighest: Color(colors.surfaceHover),
      onSurfaceVariant: Color(colors.inkMuted),
      outline: Color(colors.lineStrong),
      outlineVariant: Color(colors.line),
      shadow: Color(colors.edge),
      scrim: Color(colors.scrim),
      inverseSurface: Color(colors.ink),
      onInverseSurface: Color(colors.surface),
      inversePrimary: Color(colors.accentInk),
    );
    final tokens = StubeTokens(colors: colors);
    // Room above and below a label that wraps, which a pill has none of on its own. Flutter
    // narrows the sides at large text; the height does not shrink.
    ButtonStyle padded(double sides) => ButtonStyle(
      padding: WidgetStatePropertyAll(
        EdgeInsets.symmetric(horizontal: sides, vertical: tokens.space2),
      ),
    );
    return ThemeData(
      brightness: brightness,
      filledButtonTheme: FilledButtonThemeData(style: padded(tokens.space6)),
      outlinedButtonTheme: OutlinedButtonThemeData(
        style: padded(tokens.space6),
      ),
      textButtonTheme: TextButtonThemeData(style: padded(tokens.space3)),
      // Fields are boxed. A search or filter field keeps its line.
      inputDecorationTheme: const InputDecorationThemeData(
        border: OutlineInputBorder(),
      ),
      // The way out of every bar, as on the web.
      actionIconTheme: ActionIconThemeData(
        backButtonIconBuilder: (context) => StubeIcon(
          'chevron-left',
          semanticLabel: _onAndroid(
            MaterialLocalizations.of(context).backButtonTooltip,
          ),
        ),
        closeButtonIconBuilder: (context) => StubeIcon(
          'close',
          semanticLabel: _onAndroid(
            MaterialLocalizations.of(context).closeButtonTooltip,
          ),
        ),
      ),
      // The accent is hard to read on a toast's inverse surface.
      snackBarTheme: SnackBarThemeData(
        actionTextColor: scheme.onInverseSurface,
      ),
      // For the styles the theme does not set itself, such as a navigation label.
      fontFamily: _family(StubeFonts.sans),
      fontFamilyFallback: StubeFonts.sansFallback,
      colorScheme: scheme,
      scaffoldBackgroundColor: Color(colors.surface),
      canvasColor: Color(colors.surfaceRaised),
      cardColor: Color(colors.surfaceRaised),
      dividerColor: Color(colors.line),
      disabledColor: Color(colors.inkDisabled),
      hintColor: Color(colors.inkMuted),
      focusColor: Color(colors.focus),
      splashColor: Color(colors.surfaceHover),
      highlightColor: Color(colors.surfaceHover),
      textTheme: _textTheme(Color(colors.ink)),
      // The current tab sits on the accent's soft fill, as in the web shell's phone tab bar.
      navigationBarTheme: NavigationBarThemeData(
        indicatorColor: Color(colors.accentSoft),
        iconTheme: WidgetStateProperty.resolveWith(
          (states) => IconThemeData(
            color: Color(
              states.contains(WidgetState.selected)
                  ? colors.accentInk
                  : colors.inkMuted,
            ),
          ),
        ),
      ),
      navigationRailTheme: NavigationRailThemeData(
        indicatorColor: Color(colors.accentSoft),
        selectedIconTheme: IconThemeData(color: Color(colors.accentInk)),
      ),
      extensions: <ThemeExtension<dynamic>>[tokens],
    );
  }

  /// Android reads the name of a bar's button from its icon too, others only from the tooltip.
  static String? _onAndroid(String name) =>
      defaultTargetPlatform == TargetPlatform.android ? name : null;

  /// The type roles that Material's slots name, each built from a `stube_tokens` text role.
  static TextTheme _textTheme(Color ink) => TextTheme(
    displaySmall: _style(StubeText.display, ink),
    titleLarge: _style(StubeText.title, ink),
    titleMedium: _style(StubeText.heading, ink),
    bodyLarge: _style(StubeText.body, ink),
    bodyMedium: _style(StubeText.body, ink),
    bodySmall: _style(StubeText.meta, ink),
    labelLarge: _style(StubeText.label, ink),
  );

  /// The bundled font's name. `TextStyle.package` would prefix the system fallbacks too.
  static String _family(String name) => 'packages/stube_ui/$name';

  static FontWeight? _weight(StubeTextStyle role) => FontWeight.lerp(
    FontWeight.w100,
    FontWeight.w900,
    (role.fontWeight - 100) / 800,
  );

  static TextStyle _style(StubeTextStyle role, Color ink) => TextStyle(
    color: ink,
    fontFamily: _family(role.fontFamily),
    fontFamilyFallback: role.fontFamily == StubeFonts.mono
        ? StubeFonts.monoFallback
        : StubeFonts.sansFallback,
    fontSize: role.fontSize,
    fontWeight: _weight(role),
    letterSpacing: role.letterSpacing,
    height: role.height,
  );
}

/// The strong body text, for what must stand out in a page: a heading without a size of its own,
/// a question before something ends, and a warning. Everything else is [TextTheme.bodyMedium].
extension StubeStrongText on TextTheme {
  /// [TextTheme.bodyMedium] in the strong weight of the tokens.
  TextStyle get bodyStrong => bodyMedium!.copyWith(
    fontWeight: StubeTheme._weight(StubeText.bodyStrong),
  );
}
