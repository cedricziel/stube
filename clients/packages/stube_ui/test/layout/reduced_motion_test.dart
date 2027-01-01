import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

void main() {
  for (final (name, data, reduced) in const [
    ('no setting', MediaQueryData(), false),
    ('Android', MediaQueryData(disableAnimations: true), true),
    ('iPhone', MediaQueryData(reduceMotion: true), true),
  ]) {
    testWidgets('less_motion_when_asked: $name', (tester) async {
      late bool result;
      await tester.pumpWidget(
        MediaQuery(
          data: data,
          child: Builder(
            builder: (context) {
              result = reducedMotionOf(context);
              return const SizedBox();
            },
          ),
        ),
      );
      expect(result, reduced);
    });
  }
}
