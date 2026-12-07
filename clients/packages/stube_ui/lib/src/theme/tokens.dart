import 'package:material_ui/material_ui.dart';
import 'package:stube_tokens/stube_tokens.dart';

/// How far `a` is from `b` after `t` of the way, for a theme animation.
double _mix(double a, double b, double t) => a + (b - a) * t;

Duration _mixDuration(Duration a, Duration b, double t) => Duration(
  microseconds: _mix(
    a.inMicroseconds.toDouble(),
    b.inMicroseconds.toDouble(),
    t,
  ).round(),
);

/// A token curve as a Flutter [Cubic].
Cubic _cubic(StubeCubic curve) => Cubic(curve.x1, curve.y1, curve.x2, curve.y2);

/// Durations and curves from the motion roles (mobile-apps design D6).
@immutable
final class StubeMotion {
  /// Creates the motion roles; every value comes from `stube_tokens` unless a test overrides it.
  StubeMotion({
    this.fast = StubeDurations.fast,
    this.base = StubeDurations.base,
    this.slow = StubeDurations.slow,
    Curve? standard,
    Curve? enter,
    Curve? exit,
  }) : standard = standard ?? _cubic(StubeEasings.standard),
       enter = enter ?? _cubic(StubeEasings.enter),
       exit = exit ?? _cubic(StubeEasings.exit);

  /// Hover, toggles and other small state changes.
  final Duration fast;

  /// Menus, sheets and other overlays.
  final Duration base;

  /// Larger movements such as a page change.
  final Duration slow;

  /// The default curve.
  final Curve standard;

  /// Content arriving.
  final Curve enter;

  /// Content leaving.
  final Curve exit;

  /// The motion roles `t` of the way from `this` to `other`.
  StubeMotion lerp(StubeMotion other, double t) => StubeMotion(
    fast: _mixDuration(fast, other.fast, t),
    base: _mixDuration(base, other.base, t),
    slow: _mixDuration(slow, other.slow, t),
    standard: t < 0.5 ? standard : other.standard,
    enter: t < 0.5 ? enter : other.enter,
    exit: t < 0.5 ? exit : other.exit,
  );
}

/// Everything a widget reads from `Theme.of(context)`: the colour roles, the spacing, radius,
/// control-size and breakpoint roles, and the motion roles (mobile-apps design D6).
///
/// The values come from `stube_tokens`; nothing here is written by hand except the wiring, so a
/// regenerated token set changes the apps without touching their code.
@immutable
final class StubeTokens extends ThemeExtension<StubeTokens> {
  /// Creates the tokens from the generated values.
  StubeTokens({
    required this.colors,
    StubeMotion? motion,
    this.space1 = StubeDimensions.space1,
    this.space2 = StubeDimensions.space2,
    this.space3 = StubeDimensions.space3,
    this.space4 = StubeDimensions.space4,
    this.space5 = StubeDimensions.space5,
    this.space6 = StubeDimensions.space6,
    this.space8 = StubeDimensions.space8,
    this.space10 = StubeDimensions.space10,
    this.space12 = StubeDimensions.space12,
    this.space16 = StubeDimensions.space16,
    this.radiusXs = StubeDimensions.radiusXs,
    this.radiusSm = StubeDimensions.radiusSm,
    this.radiusMd = StubeDimensions.radiusMd,
    this.radiusLg = StubeDimensions.radiusLg,
    this.radiusXl = StubeDimensions.radiusXl,
    this.radiusFull = StubeDimensions.radiusFull,
    this.controlSm = StubeDimensions.controlSm,
    this.controlMd = StubeDimensions.controlMd,
    this.controlLg = StubeDimensions.controlLg,
    this.touchTarget = StubeDimensions.touchTarget,
    this.targetMin = StubeDimensions.targetMin,
    this.iconSm = StubeDimensions.iconSm,
    this.iconMd = StubeDimensions.iconMd,
    this.iconLg = StubeDimensions.iconLg,
    this.titlebar = StubeDimensions.titlebar,
    this.dock = StubeDimensions.dock,
    this.breakpointCompact = StubeDimensions.breakpointCompact,
  }) : motion = motion ?? StubeMotion();

  /// The colour roles of this theme, as ARGB values.
  final StubeColors colors;

  /// Durations and curves.
  final StubeMotion motion;

  // The gaps roles, each named and described in [StubeDimensions].
  /// The `space1` role of [StubeDimensions].
  final double space1;

  /// The `space2` role of [StubeDimensions].
  final double space2;

  /// The `space3` role of [StubeDimensions].
  final double space3;

  /// The `space4` role of [StubeDimensions].
  final double space4;

  /// The `space5` role of [StubeDimensions].
  final double space5;

  /// The `space6` role of [StubeDimensions].
  final double space6;

  /// The `space8` role of [StubeDimensions].
  final double space8;

  /// The `space10` role of [StubeDimensions].
  final double space10;

  /// The `space12` role of [StubeDimensions].
  final double space12;

  /// The `space16` role of [StubeDimensions].
  final double space16;

  // The radii roles, each named and described in [StubeDimensions].
  /// The `radiusXs` role of [StubeDimensions].
  final double radiusXs;

  /// The `radiusSm` role of [StubeDimensions].
  final double radiusSm;

  /// The `radiusMd` role of [StubeDimensions].
  final double radiusMd;

  /// The `radiusLg` role of [StubeDimensions].
  final double radiusLg;

  /// The `radiusXl` role of [StubeDimensions].
  final double radiusXl;

  /// The `radiusFull` role of [StubeDimensions].
  final double radiusFull;

  // The sizes roles, each named and described in [StubeDimensions].
  /// The `controlSm` role of [StubeDimensions].
  final double controlSm;

  /// The `controlMd` role of [StubeDimensions].
  final double controlMd;

  /// The `controlLg` role of [StubeDimensions].
  final double controlLg;

  /// The `touchTarget` role of [StubeDimensions].
  final double touchTarget;

  /// The `targetMin` role of [StubeDimensions].
  final double targetMin;

  /// The `iconSm` role of [StubeDimensions].
  final double iconSm;

  /// The `iconMd` role of [StubeDimensions].
  final double iconMd;

  /// The `iconLg` role of [StubeDimensions].
  final double iconLg;

  /// The `titlebar` role of [StubeDimensions].
  final double titlebar;

  /// The `dock` role of [StubeDimensions].
  final double dock;

  /// The `breakpointCompact` role of [StubeDimensions].
  final double breakpointCompact;

  /// The spacing roles, in order, for a component that lays out by index.
  List<double> get spaces => <double>[
    space1,
    space2,
    space3,
    space4,
    space5,
    space6,
    space8,
    space10,
    space12,
    space16,
  ];

  @override
  StubeTokens copyWith() => this;

  @override
  StubeTokens lerp(ThemeExtension<StubeTokens>? other, double t) {
    if (other is! StubeTokens) return this;
    // Colour roles swap rather than blend: half of two themes names no theme at all.
    return StubeTokens(
      colors: t < 0.5 ? colors : other.colors,
      motion: motion.lerp(other.motion, t),
      space1: _mix(space1, other.space1, t),
      space2: _mix(space2, other.space2, t),
      space3: _mix(space3, other.space3, t),
      space4: _mix(space4, other.space4, t),
      space5: _mix(space5, other.space5, t),
      space6: _mix(space6, other.space6, t),
      space8: _mix(space8, other.space8, t),
      space10: _mix(space10, other.space10, t),
      space12: _mix(space12, other.space12, t),
      space16: _mix(space16, other.space16, t),
      radiusXs: _mix(radiusXs, other.radiusXs, t),
      radiusSm: _mix(radiusSm, other.radiusSm, t),
      radiusMd: _mix(radiusMd, other.radiusMd, t),
      radiusLg: _mix(radiusLg, other.radiusLg, t),
      radiusXl: _mix(radiusXl, other.radiusXl, t),
      radiusFull: _mix(radiusFull, other.radiusFull, t),
      controlSm: _mix(controlSm, other.controlSm, t),
      controlMd: _mix(controlMd, other.controlMd, t),
      controlLg: _mix(controlLg, other.controlLg, t),
      touchTarget: _mix(touchTarget, other.touchTarget, t),
      targetMin: _mix(targetMin, other.targetMin, t),
      iconSm: _mix(iconSm, other.iconSm, t),
      iconMd: _mix(iconMd, other.iconMd, t),
      iconLg: _mix(iconLg, other.iconLg, t),
      titlebar: _mix(titlebar, other.titlebar, t),
      dock: _mix(dock, other.dock, t),
      breakpointCompact: _mix(breakpointCompact, other.breakpointCompact, t),
    );
  }
}
