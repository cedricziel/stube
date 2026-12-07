import 'package:material_ui/material_ui.dart';

/// The Stube General app (mobile-apps design D1): the shell that hosts every module, natively or as web content. Its screens arrive with the groups that add them.
void main() {
  runApp(const StubeApp());
}

/// The app's root, which owns the theme and the first screen.
class StubeApp extends StatelessWidget {
  /// Creates the app.
  const StubeApp({super.key});

  @override
  Widget build(BuildContext context) {
    return const MaterialApp(title: 'General', home: PlaceholderScreen());
  }
}

/// What a person sees until the app has a first screen.
class PlaceholderScreen extends StatelessWidget {
  /// Creates the placeholder.
  const PlaceholderScreen({super.key});

  @override
  Widget build(BuildContext context) {
    return const Scaffold(body: Center(child: Text('The app is being built.')));
  }
}
