import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

/// Heavy icons beside the thin ones of the shared set look like two apps.
void main() {
  test('hub_and_the_shared_parts_draw_the_shared_icons', () {
    final heavy = RegExp(r'\bIcons\.(\w+)');
    final found = <String>{
      for (final root in ['lib', '../../packages/stube_ui/lib'])
        for (final file in Directory(root).listSync(recursive: true))
          if (file is File && file.path.endsWith('.dart'))
            for (final use in heavy.allMatches(file.readAsStringSync()))
              use[1]!,
    };
    // The dot of an unread notification, and the mark of a picture that moves.
    expect(found.difference({'circle', 'motion_photos_on'}), isEmpty);
  });
}
