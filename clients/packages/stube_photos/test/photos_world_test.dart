import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:stube_photos/src/photos_map_view.dart';
import 'package:stube_photos/src/photos_world.dart';

import 'support/map_server.dart';

void main() {
  test('reads the land, its lakes and the towns in both languages', () async {
    final world = await PhotosWorld.read(
      Uint8List.fromList(MapServer().basemap),
    );
    final box = world.land.single.box;
    final corner = photosMapSpot(-20, 70);
    expect(box.left, closeTo(corner.dx, 1e-9));
    expect(box.top, closeTo(corner.dy, 1e-9));
    expect(world.lakes, hasLength(1));
    expect(world.borders, hasLength(1));
    expect(
      [for (final town in world.towns) (town.name, town.german)],
      [('Cologne', 'Köln'), ('Near', '')],
    );

    // Far away and close up, the land covers the same ground.
    for (final scale in [400.0, 100000.0]) {
      final path = world.land.single.at(scale);
      bool covers(double longitude, double latitude) => path.contains(
        photosMapSpot(longitude, latitude) * PhotosWorldShape.unit,
      );
      expect(covers(10, 50), isTrue);
      expect(covers(-30, 50), isFalse);
    }
  });
}
