import 'package:flutter/widgets.dart';
import 'package:flutter_svg/flutter_svg.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:stube_tokens/stube_tokens.dart';
import 'package:stube_ui/stube_ui.dart';

Widget around(Widget child) => Directionality(
  textDirection: TextDirection.ltr,
  child: Center(child: child),
);

void main() {
  testWidgets('known_icon_name_renders_svg', (tester) async {
    await tester.pumpWidget(around(const StubeIcon('photos')));

    expect(find.byType(SvgPicture), findsOneWidget);
    expect(
      tester.getSize(find.byType(StubeIcon)),
      const Size(StubeDimensions.iconMd, StubeDimensions.iconMd),
    );
    expect(StubeIcon.sourceOf('photos'), stubeIcons['photos']);
  });

  testWidgets('unknown_icon_name_falls_back_to_module_icon', (tester) async {
    expect(stubeIcons, contains(StubeIcon.fallback));
    expect(StubeIcon.sourceOf('telescope'), stubeIcons[StubeIcon.fallback]);

    await tester.pumpWidget(around(const StubeIcon('telescope')));

    expect(find.byType(SvgPicture), findsOneWidget);
  });
}
