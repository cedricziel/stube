import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:stube_ui/stube_ui.dart';

const _font = 'packages/stube_ui/fonts/atkinson-hyperlegible-next.ttf';

/// Loads the app's bundled text font, so a screen export draws what a phone shows.
///
/// Read from the source tree: a run from the workspace root has no app asset bundle.
Future<void> loadBundledFont() async {
  var root = Directory.current;
  while (!File('${root.path}/$_font').existsSync()) {
    if (root.parent.path == root.path) fail('No $_font above this directory');
    root = root.parent;
  }
  final bytes = await File('${root.path}/$_font').readAsBytes();
  await (FontLoader(
    StubeTheme.light().textTheme.bodyLarge!.fontFamily!,
  )..addFont(Future.value(ByteData.sublistView(bytes)))).load();
}
