import 'dart:convert';
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

/// The pixels [style] covers when it writes a German line.
Future<int> _ink(WidgetTester tester, TextStyle style) async {
  final key = GlobalKey();
  await tester.pumpWidget(
    Directionality(
      textDirection: TextDirection.ltr,
      child: Center(
        child: RepaintBoundary(
          key: key,
          child: Text('Grüße aus Köln', style: style),
        ),
      ),
    ),
  );
  final box = key.currentContext!.findRenderObject()! as RenderRepaintBoundary;
  return (await tester.runAsync(() async {
    final image = await box.toImage();
    final data = (await image.toByteData(format: ui.ImageByteFormat.rawRgba))!;
    var ink = 0;
    for (var i = 3; i < data.lengthInBytes; i += 4) {
      ink += data.getUint8(i);
    }
    return ink;
  }))!;
}

void main() {
  testWidgets('the app carries the typeface, and its weights differ', (
    tester,
  ) async {
    final manifest = jsonDecode(
      await rootBundle.loadString('FontManifest.json'),
    ) as List<Object?>;
    for (final name in ['Next', 'Mono']) {
      final family = 'packages/stube_ui/Atkinson Hyperlegible $name';
      final entry = manifest.cast<Map<String, Object?>>().singleWhere(
        (entry) => entry['family'] == family,
      );
      final loader = FontLoader(family);
      for (final font
          in (entry['fonts']! as List).cast<Map<String, Object?>>()) {
        loader.addFont(rootBundle.load(font['asset']! as String));
      }
      await loader.load();

      TextStyle at(FontWeight weight) => StubeTheme.light()
          .textTheme
          .displaySmall!
          .copyWith(fontFamily: family, fontWeight: weight);
      // One variable file: the weight has to move its axis, with no help per style.
      final light = await _ink(tester, at(FontWeight.w200));
      final regular = await _ink(tester, at(FontWeight.w400));
      final bold = await _ink(tester, at(FontWeight.w700));
      expect(regular, greaterThan(light * 1.2), reason: name);
      expect(bold, greaterThan(regular * 1.2), reason: name);
    }
  });

  test('the licence page names the typeface', () async {
    TestWidgetsFlutterBinding.ensureInitialized();
    registerFontLicenses();
    final licence = await LicenseRegistry.licenses.firstWhere(
      (entry) => entry.packages.contains('Atkinson Hyperlegible'),
    );

    expect(
      licence.paragraphs.map((paragraph) => paragraph.text).join(' '),
      contains('SIL OPEN FONT LICENSE'),
    );
  });
}
