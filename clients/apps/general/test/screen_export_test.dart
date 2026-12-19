// Opt-in host captures of the production General shell. See the guide's "Regenerate" section in
// docs/general-modules.md. Routine test runs skip this file and write nothing.
import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:general/modules/module_shell.dart';
import 'package:general/web_session_cleanup.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/cookie_store.dart';
import 'support/fixture.dart';

const _screens = {'files-page', 'modules'};
const _size = Size(393, 852);
const _pixelRatio = 3.0;
const _fontFamily = 'Atkinson Hyperlegible Next';
const _key = ValueKey('general-screen-capture');

void main() {
  final output = Platform.environment['GENERAL_SCREEN_EXPORT_DIR'];
  const screen = String.fromEnvironment('GENERAL_SCREEN');
  final fontPath =
      Platform.environment['GENERAL_SCREEN_EXPORT_FONT'] ??
      '/System/Library/Fonts/Supplemental/Arial.ttf';

  setUp(() async {
    final font = await File(fontPath).readAsBytes();
    for (final family in [_fontFamily, 'Roboto']) {
      await (FontLoader(
        family,
      )..addFont(Future.value(ByteData.sublistView(font)))).load();
    }
    final flutterRoot = Platform.environment['FLUTTER_ROOT'];
    if (flutterRoot == null) {
      fail('Run this exporter through flutter so FLUTTER_ROOT is set.');
    }
    final icons = await File(
      '$flutterRoot/bin/cache/artifacts/material_fonts/MaterialIcons-Regular.otf',
    ).readAsBytes();
    await (FontLoader(
      'MaterialIcons',
    )..addFont(Future.value(ByteData.sublistView(icons)))).load();
  });

  testWidgets('exports a settled production General screen', (tester) async {
    expect(_screens, contains(screen));
    final phone = await real(tester, Phone.create);
    addTearDown(() => real(tester, phone.dispose));
    final session = (await real(tester, phone.seed))!;
    final list = ModuleList()
      ..items = [
        module('files', name: 'Files'),
        module('photos', name: 'Photos', icon: 'photos'),
        module('music', name: 'Music', icon: 'music'),
        module('backups', nav: false),
      ];
    tester.view.physicalSize = _size * _pixelRatio;
    tester.view.devicePixelRatio = _pixelRatio;
    tester.platformDispatcher.textScaleFactorTestValue = 1;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);

    await tester.pumpWidget(
      RepaintBoundary(
        key: _key,
        child: MaterialApp(
          debugShowCheckedModeBanner: false,
          theme: StubeTheme.light().copyWith(
            splashFactory: NoSplash.splashFactory,
          ),
          darkTheme: StubeTheme.dark(),
          themeMode: ThemeMode.light,
          home: ModuleShell(
            session: session,
            sessions: phone.sessions(),
            httpClient: list.client,
            webSession: WebSessionCleanup(FakeCookieStore()),
            onSignInAgain: () {},
            onSignedOut: (_, _) {},
            openInBrowser: (_) async => true,
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    if (screen == 'modules') {
      await tester.tap(find.text('Settings'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Modules'));
      await tester.pumpAndSettle();
    }
    expect(find.byType(StubeLoading), findsNothing);
    expect(tester.takeException(), isNull);
    expect(tester.getSize(find.byKey(_key)), _size);

    final directory = Directory(output!);
    await tester.runAsync(() => directory.create(recursive: true));
    final boundary = tester.renderObject<RenderRepaintBoundary>(
      find.byKey(_key),
    );
    final image = await boundary.toImage(pixelRatio: _pixelRatio);
    final data = await tester.runAsync(
      () => image.toByteData(format: ui.ImageByteFormat.png),
    );
    await tester.runAsync(
      () =>
          File('${directory.path}/$screen.png')
              .writeAsBytes(data!.buffer.asUint8List()),
    );
    image.dispose();
  }, skip: output == null || screen.isEmpty);
}
