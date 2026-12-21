// The Photos launcher icons and launch screens: what the catalogs and resources hold, that they come
// from the approved Photos mark, and that the native files point at them. Read from the checked-in
// files, with no platform, no simulator and no network. Regeneration is checked by
// `python3 scripts/brand_export.py --check`.

import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:crypto/crypto.dart';
import 'package:flutter_test/flutter_test.dart';

const _ios = 'ios/Runner/Assets.xcassets';
const _photosSource = 'docs/design/photos-mark-candidate.svg';

// The repository root, from the app folder the tests run in.
String _repo(String path) => '../../../$path';

String _read(String path) => File(path).readAsStringSync();

Object? _json(String path) => jsonDecode(_read(path));

/// A PNG this repository writes: 8 bits, filter 0, RGB (colour type 2) or RGBA (6).
final class _Png {
  _Png(Uint8List bytes) {
    const signature = <int>[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];
    expect(bytes.sublist(0, 8), signature, reason: 'not a PNG');
    final data = ByteData.sublistView(bytes);
    final idat = BytesBuilder();
    var position = 8;
    while (position < bytes.length) {
      final length = data.getUint32(position);
      final kind = ascii.decode(bytes.sublist(position + 4, position + 8));
      final body = bytes.sublist(position + 8, position + 8 + length);
      if (kind == 'IHDR') {
        width = ByteData.sublistView(body).getUint32(0);
        height = ByteData.sublistView(body).getUint32(4);
        colorType = body[9];
      } else if (kind == 'IDAT') {
        idat.add(body);
      }
      position += 12 + length;
    }
    final channels = colorType == 2 ? 3 : 4;
    final raw = zlib.decode(idat.toBytes());
    final stride = width * channels;
    pixels = Uint8List(stride * height);
    for (var y = 0; y < height; y++) {
      expect(raw[y * (stride + 1)], 0, reason: 'filter type');
      pixels.setRange(y * stride, (y + 1) * stride, raw, y * (stride + 1) + 1);
    }
    this.channels = channels;
  }

  factory _Png.at(String path) => _Png(File(path).readAsBytesSync());

  late final int width;
  late final int height;
  late final int colorType;
  late final int channels;
  late final Uint8List pixels;

  bool get opaque => colorType == 2;

  /// The pixel at [x], [y] as r, g, b, a (a is 255 for an opaque image).
  List<int> at(int x, int y) {
    final o = (y * width + x) * channels;
    return <int>[
      pixels[o],
      pixels[o + 1],
      pixels[o + 2],
      channels == 4 ? pixels[o + 3] : 255,
    ];
  }

  /// Whether any pixel is visible (alpha above zero).
  bool get hasInk {
    if (channels == 3) return true;
    for (var o = 3; o < pixels.length; o += 4) {
      if (pixels[o] > 0) return true;
    }
    return false;
  }
}

void main() {
  group('the approved Photos mark', () {
    test('the_exported_source_is_the_one_both_reviews_approved', () {
      final record =
          _json(_repo('docs/design/brand-asset-approval.json'))!
              as Map<String, Object?>;
      final sources = record['sources']! as Map<String, Object?>;
      final entry = sources[_photosSource]! as Map<String, Object?>;
      final digest = sha256.convert(
        File(_repo(_photosSource)).readAsBytesSync(),
      );
      expect(entry['sha256'], digest.toString());
      final reviews = entry['reviews']! as Map<String, Object?>;
      for (final name in <String>['small_size', 'monochrome']) {
        final review = reviews[name]! as Map<String, Object?>;
        expect(review['status'], 'approved', reason: name);
        expect(review['reviewer'], isNotEmpty);
      }
    });
  });

  group('iOS', () {
    test('photos_ios_icon_slots_and_launch_sources_use_approved_mark', () {
      final catalog =
          _json('$_ios/AppIcon.appiconset/Contents.json')!
              as Map<String, Object?>;
      final images = (catalog['images']! as List<Object?>)
          .cast<Map<String, Object?>>();

      final sized = images.where((i) => i['platform'] == null).toList();
      expect(sized.map((i) => i['idiom']).toSet(), <String>{
        'iphone',
        'ipad',
        'ios-marketing',
      }, reason: 'iPhone, iPad and the store icon');
      expect(sized, hasLength(19));
      for (final image in sized) {
        final points = double.parse(
          (image['size']! as String).split('x').first,
        );
        final scale = int.parse(
          (image['scale']! as String).replaceAll('x', ''),
        );
        final png = _Png.at('$_ios/AppIcon.appiconset/${image['filename']}');
        final pixels = (points * scale).round();
        expect(png.width, pixels, reason: '${image['filename']} width');
        expect(png.height, pixels, reason: '${image['filename']} height');
        expect(png.opaque, isTrue, reason: '${image['filename']} has no alpha');
        // Full bleed: the corners carry the tile colour, not transparency or a mask.
        expect(png.at(0, 0), <int>[0x1b, 0x6b, 0x62, 255]);
        expect(png.at(pixels - 1, pixels - 1), <int>[0x1b, 0x6b, 0x62, 255]);
      }

      final appearances = <String, String>{
        for (final image in images.where((i) => i['appearances'] != null))
          ((image['appearances']! as List<Object?>).first!
                      as Map<String, Object?>)['value']!
                  as String:
              image['filename']! as String,
      };
      expect(appearances.keys.toSet(), <String>{'dark', 'tinted'});
      for (final file in appearances.values) {
        final png = _Png.at('$_ios/AppIcon.appiconset/$file');
        expect(<int>[png.width, png.height], <int>[1024, 1024]);
        expect(png.opaque, isTrue, reason: '$file has no alpha');
      }
      final tinted = _Png.at(
        '$_ios/AppIcon.appiconset/${appearances['tinted']}',
      );
      for (final point in <List<int>>[
        <int>[0, 0],
        <int>[512, 512],
        <int>[400, 600],
      ]) {
        final p = tinted.at(point[0], point[1]);
        expect(p[0] == p[1] && p[1] == p[2], isTrue, reason: 'grey only');
      }

      final launch =
          _json('$_ios/LaunchImage.imageset/Contents.json')!
              as Map<String, Object?>;
      final launchImages = (launch['images']! as List<Object?>)
          .cast<Map<String, Object?>>();
      expect(launchImages, hasLength(6), reason: '1x to 3x, light and dark');
      for (final image in launchImages) {
        final scale = int.parse(
          (image['scale']! as String).replaceAll('x', ''),
        );
        final png = _Png.at('$_ios/LaunchImage.imageset/${image['filename']}');
        expect(<int>[png.width, png.height], <int>[288 * scale, 288 * scale]);
        expect(png.opaque, isFalse, reason: 'the mark alone on transparency');
        expect(png.at(0, 0)[3], 0, reason: 'the launch colour shows around it');
        expect(png.hasInk, isTrue);
      }
      expect(
        launchImages.where((i) => i['appearances'] != null),
        hasLength(3),
        reason: 'a dark launch image per scale',
      );

      final colors =
          _json('$_ios/LaunchBackground.colorset/Contents.json')!
              as Map<String, Object?>;
      final entries = (colors['colors']! as List<Object?>)
          .cast<Map<String, Object?>>();
      expect(entries, hasLength(2), reason: 'a day and a dark colour');
      expect(entries.where((c) => c['appearances'] != null), hasLength(1));
    });

    test('the_launch_storyboard_centres_the_launch_image_on_the_launch_colour', () {
      final storyboard = _read('ios/Runner/Base.lproj/LaunchScreen.storyboard');
      expect(storyboard, contains('launchScreen="YES"'));
      expect(storyboard, contains('image="LaunchImage"'));
      expect(
        storyboard,
        contains('<color key="backgroundColor" name="LaunchBackground"/>'),
      );
      expect(storyboard, contains('firstAttribute="centerX"'));
      expect(storyboard, contains('firstAttribute="centerY"'));
      expect(storyboard, contains('<namedColor name="LaunchBackground">'));
      expect(
        storyboard,
        contains('<image name="LaunchImage" width="288" height="288"/>'),
      );
      expect(
        RegExp(
          r'<key>UILaunchStoryboardName</key>\s*<string>LaunchScreen</string>',
        ).hasMatch(_read('ios/Runner/Info.plist')),
        isTrue,
      );
      expect(
        _read('ios/Runner.xcodeproj/project.pbxproj'),
        contains('ASSETCATALOG_COMPILER_APPICON_NAME = AppIcon;'),
      );
    });
  });
}
