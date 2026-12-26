import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';

const _assets = 'ios/Runner/Assets.xcassets';
const _res = 'android/app/src/main/res';

String _read(String path) => File(path).readAsStringSync();

void _square(String path, int size, {bool opaque = false}) {
  final bytes = ByteData.sublistView(File(path).readAsBytesSync());
  expect(bytes.getUint32(16), size, reason: path);
  expect(bytes.getUint32(20), size, reason: path);
  if (opaque) expect(bytes.getUint8(25), 2, reason: path);
}

void main() {
  test('general_ios_icon_slots_and_launch_sources_use_stube_mark', () {
    for (final folder in ['AppIcon.appiconset', 'LaunchImage.imageset']) {
      final path = '$_assets/$folder';
      final catalog =
          jsonDecode(_read('$path/Contents.json')) as Map<String, dynamic>;
      final images = (catalog['images'] as List).cast<Map<String, dynamic>>();
      final icon = folder.startsWith('AppIcon');
      final slots = <String>{};
      for (final image in images) {
        final size = icon
            ? double.parse((image['size'] as String).split('x').first)
            : 288;
        final scale = int.parse((image['scale'] as String? ?? '1x')[0]);
        final appearances = image['appearances'] as List?;
        final variant = appearances == null
            ? 'light'
            : (appearances.single as Map)['value'];
        slots.add("${image['idiom']}-$size-$scale-$variant");
        _square(
          "$path/${image['filename']}",
          (size * scale).round(),
          opaque: icon,
        );
      }
      if (icon) {
        expect(
          slots,
          containsAll([
            'iphone-60.0-3-light',
            'ipad-83.5-2-light',
            'ios-marketing-1024.0-1-light',
            for (final variant in ['light', 'dark', 'tinted'])
              'universal-1024.0-1-$variant',
          ]),
        );
      } else {
        expect(
          slots,
          containsAll([
            for (final variant in ['light', 'dark'])
              for (var scale = 1; scale <= 3; scale++)
                'universal-288-$scale-$variant',
          ]),
        );
      }
    }
    final launch = _read('ios/Runner/Base.lproj/LaunchScreen.storyboard');
    expect(launch, contains('image="LaunchImage"'));
    expect(launch, contains('key="backgroundColor" name="LaunchBackground"'));
    expect(
      _read('$_assets/LaunchBackground.colorset/Contents.json'),
      contains('"dark"'),
    );
  });

  test('general_android_legacy_launch_theme_adaptive_splash_and_monochrome_are_complete', () {
    final manifest = _read('android/app/src/main/AndroidManifest.xml');
    for (final name in ['ic_launcher', 'ic_launcher_round']) {
      expect(manifest, contains('"@mipmap/$name"'));
      final adaptive = _read('$_res/mipmap-anydpi-v26/$name.xml');
      expect(adaptive, contains('@mipmap/ic_launcher_foreground'));
      expect(adaptive, contains('@mipmap/ic_launcher_monochrome'));
    }
    for (final density in {
      'mdpi': 1.0,
      'hdpi': 1.5,
      'xhdpi': 2.0,
      'xxhdpi': 3.0,
      'xxxhdpi': 4.0,
    }.entries) {
      final mip = '$_res/mipmap-${density.key}/ic_launcher';
      for (final suffix in ['', '_round', '_monochrome', '_foreground']) {
        final dp = ['', '_round'].contains(suffix) ? 48 : 108;
        _square('$mip$suffix.png', (dp * density.value).round());
      }
      for (final mode in ['', '-night']) {
        _square(
          '$_res/drawable$mode-${density.key}/launch_mark.png',
          (288 * density.value).round(),
        );
      }
    }
    for (final mode in ['', '-night']) {
      expect(
        _read('$_res/values$mode/styles.xml'),
        contains('@drawable/launch_background'),
      );
      expect(
        _read('$_res/values$mode-v31/styles.xml'),
        contains('@drawable/launch_mark'),
      );
    }
    expect(
      _read('$_res/drawable/launch_background.xml'),
      contains('@drawable/launch_mark'),
    );
  });
}
