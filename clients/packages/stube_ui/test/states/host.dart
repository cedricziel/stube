import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

/// A screen with the Day theme around `child`, as an app shows it.
Widget host(Widget child) => MaterialApp(
  theme: StubeTheme.light(),
  home: Scaffold(body: child),
);
