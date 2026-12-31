import 'package:material_ui/material_ui.dart';

import '../texts/stube_language.dart';

/// Shows a dialog in the language of the screen around [context], with what a screen reader says
/// about the dialog and about the area behind it. Use it instead of `showDialog`: a dialog is
/// outside the screen that opens it, and would be in English.
Future<T?> showStubeDialog<T>({
  required BuildContext context,
  required WidgetBuilder builder,
  bool barrierDismissible = true,
  RouteSettings? routeSettings,
}) => showDialog<T>(
  context: context,
  barrierDismissible: barrierDismissible,
  routeSettings: routeSettings,
  barrierLabel: StubeTranslated.materialOf(context).modalBarrierDismissLabel,
  builder: (context) => StubeTranslated(child: Builder(builder: builder)),
);
