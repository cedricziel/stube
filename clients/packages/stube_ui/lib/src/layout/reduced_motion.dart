import 'package:flutter/widgets.dart';

/// Whether the person asked the system for less motion.
///
/// Android reports it as [MediaQueryData.disableAnimations], an iPhone as
/// [MediaQueryData.reduceMotion].
bool reducedMotionOf(BuildContext context) =>
    MediaQuery.disableAnimationsOf(context) ||
    MediaQuery.reduceMotionOf(context);
