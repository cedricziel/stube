import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

/// A bare app around `child` with the Day theme, for widgets that bring their own `Scaffold`.
Widget app(Widget child) => MaterialApp(theme: StubeTheme.light(), home: child);
