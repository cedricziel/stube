// The shipped app's start, in the order `main` runs it. This file sets up no Flutter binding
// before the code under test (no `testWidgets`, no `TestWidgetsFlutterBinding`): arming the share
// intake listens on a platform channel, which needs the binding that `main` must create first.

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/main.dart';

void main() {
  test(
    'starting_on_android_arms_the_share_import_with_no_binding_made_before',
    () {
      Widget? run;

      startPhotos(TargetPlatform.android, (app) => run = app);

      expect(run, isA<StubeApp>());
      expect((run! as StubeApp).shareImport, isNotNull);
    },
  );

  test('starting_on_ios_arms_the_share_import_over_the_inbox_with_no_binding_made_before', () {
    Widget? run;

    startPhotos(TargetPlatform.iOS, (app) => run = app);

    expect((run! as StubeApp).shareImport?.inbox, isNotNull);
  });

  test('starting_on_another_platform_does_not_arm_the_share_import', () {
    Widget? run;

    startPhotos(TargetPlatform.linux, (app) => run = app);

    expect((run! as StubeApp).shareImport, isNull);
  });
}
