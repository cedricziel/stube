import 'dart:ui';

import 'package:flutter_test/flutter_test.dart';
import 'package:stube_photos/src/photos_map_view.dart';

const _phone = Size(390, 700);

void main() {
  PhotosMapView at(double longitude, double latitude, double zoom) =>
      PhotosMapView(photosMapSpot(longitude, latitude), zoom);

  PhotosMapArea area(String text) => PhotosMapArea.tryParse(text)!;

  test('puts places where web mercator has them', () {
    expect(photosMapSpot(0, 0), const Offset(0.5, 0.5));
    final munich = photosMapSpot(11.5755, 48.1374);
    expect(munich.dx, closeTo(0.53215, 1e-5));
    expect(munich.dy, closeTo(0.34695, 1e-4));
    expect(photosMapSpot(180, -90).dy, closeTo(1, 1e-9));
  });

  test('never shows a place twice and never leaves the world', () {
    final far = at(200, 0, -5).settledIn(_phone);
    expect(far.scale, closeTo(390, 1e-6));
    expect(far.centre.dy, 0.5);
    expect(far.centre.dx, closeTo(20 / 360, 1e-9));
    final north = at(0, 89, 4).settledIn(_phone);
    expect(north.seen(_phone).top, closeTo(0, 1e-9));
    expect(at(0, 0, 30).settledIn(_phone).zoom, PhotosMapView.maxZoom);
  });

  test('keeps what is under the fingers while it zooms', () {
    final view = at(10, 50, 4);
    const focus = Offset(80, -120);
    final spot = view.centre + focus / view.scale;
    final closer = view.zoomed(1.5, _phone, focus: focus);
    expect(closer.zoom, 5.5);
    final there = closer.onScreen(spot, _phone) - _phone.center(Offset.zero);
    expect((there - focus).distance, lessThan(1e-6));
  });

  test('follows a finger and shows a place across the 180th meridian', () {
    final view = at(179, 0, 5);
    final fiji = view.onScreen(photosMapSpot(-179, 0), _phone);
    expect(fiji.dx, closeTo(195 + 2 / 360 * view.scale, 1e-6));
    final dragged = view.moved(const Offset(-100, 40), _phone);
    final after = dragged.onScreen(photosMapSpot(-179, 0), _phone);
    expect((after - fiji - const Offset(-100, 40)).distance, lessThan(1e-6));
  });

  test('shows an area in full, also across the 180th meridian', () {
    for (final text in ['8,46,14,50', '170,-20,-170,0']) {
      final view = PhotosMapView.fitting(area(text), _phone);
      final [west, south, east, north] = [
        for (final side in text.split(',')) double.parse(side),
      ];
      final corners = [
        view.onScreen(photosMapSpot(west, north), _phone),
        view.onScreen(photosMapSpot(east, south), _phone),
      ];
      for (final corner in corners) {
        expect((Offset.zero & _phone).contains(corner), isTrue, reason: text);
      }
      expect(corners[1].dx - corners[0].dx, closeTo(390 - 144, 1));
    }
    final spot = area('11.5,48.1,11.5,48.1');
    expect(PhotosMapView.fitting(spot, _phone).zoom, PhotosMapView.maxZoom);
    expect(spot.closestExtent, 0);
    expect(PhotosMapArea.tryParse('1,2,3'), isNull);
    expect(PhotosMapArea.tryParse('1,2,3,x'), isNull);
  });

  test('asks for whole cells of the grid', () {
    final (:bbox, :zoom) = at(0, 0, 3).question(_phone);
    expect(zoom, 2);
    final [west, south, east, north] = [
      for (final side in bbox.split(',')) double.parse(side),
    ];
    for (final longitude in [west, east]) {
      expect((longitude / 22.5).roundToDouble() * 22.5, longitude);
    }
    expect(south, closeTo(-north, 1e-6));
    final world = at(0, 0, 0).settledIn(_phone).question(_phone);
    expect(world.zoom, 0);
    expect(world.bbox, '-180.0000000,-90.0000000,180.0000000,90.0000000');
    final pacific = at(179, 0, 5).question(_phone).bbox.split(',');
    expect(double.parse(pacific[0]), greaterThan(double.parse(pacific[2])));
  });

  test('goes the short way around the world', () {
    final half = at(170, 0, 4).toward(at(-170, 0, 6), 0.5);
    expect(half.centre.dx, closeTo(1, 1e-9));
    expect(half.zoom, 5);
  });
}
