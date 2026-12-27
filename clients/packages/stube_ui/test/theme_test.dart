import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_tokens/stube_tokens.dart';
import 'package:stube_ui/stube_ui.dart';

void main() {
  test('theme_uses_token_primary_for_color_scheme', () {
    final theme = StubeTheme.light();

    expect(theme.colorScheme.brightness, Brightness.light);
    expect(theme.colorScheme.primary, Color(StubeColors.light.accent));
    expect(theme.colorScheme.onPrimary, Color(StubeColors.light.onAccent));
    expect(theme.scaffoldBackgroundColor, Color(StubeColors.light.surface));
    expect(theme.dividerColor, Color(StubeColors.light.line));
    expect(theme.extension<StubeTokens>()?.colors, StubeColors.light);
    expect(theme.extension<StubeTokens>()?.space4, StubeDimensions.space4);
  });

  test('dark_theme_uses_dark_roles', () {
    final theme = StubeTheme.dark();

    expect(theme.brightness, Brightness.dark);
    expect(theme.colorScheme.surface, Color(StubeColors.dark.surface));
    expect(theme.colorScheme.onSurface, Color(StubeColors.dark.ink));
    expect(theme.colorScheme.primary, Color(StubeColors.dark.accent));
    expect(theme.extension<StubeTokens>()?.colors, StubeColors.dark);
  });

  test('tokens_extension_lerps', () {
    final day = StubeTokens(colors: StubeColors.light, space4: 8, radiusMd: 4);
    final evening = StubeTokens(
      colors: StubeColors.dark,
      space4: 16,
      radiusMd: 12,
    );

    final middle = day.lerp(evening, 0.5);
    expect(middle.space4, 12);
    expect(middle.radiusMd, 8);
    // Roles swap at the midpoint; they never name a colour the tokens do not define.
    expect(middle.colors, StubeColors.dark);
    expect(day.lerp(evening, 0.25).colors, StubeColors.light);
    expect(day.lerp(null, 0.5), same(day));
  });

  test('the_current_tab_is_marked_in_the_accent_fill', () {
    for (final (theme, colors) in [
      (StubeTheme.light(), StubeColors.light),
      (StubeTheme.dark(), StubeColors.dark),
    ]) {
      final soft = Color(colors.accentSoft);
      expect(theme.navigationBarTheme.indicatorColor, soft);
      expect(theme.navigationRailTheme.indicatorColor, soft);
    }
  });

  test('a_toast_action_reads_as_clearly_as_its_message', () {
    for (final theme in [StubeTheme.light(), StubeTheme.dark()]) {
      expect(
        theme.snackBarTheme.actionTextColor,
        theme.colorScheme.onInverseSurface,
      );
    }
  });
}
