import 'dart:convert';
import 'dart:typed_data';
import 'dart:ui';

import 'package:flutter/foundation.dart' show compute;

import 'photos_map_view.dart';

/// An outline of the world, with the box it lies in, as spots from 0 to 1.
class PhotosWorldShape {
  PhotosWorldShape._(_Lines lines, {required bool closed})
    : box = lines.box,
      _close = _pathOf(lines.fine, closed: closed),
      _far = _pathOf(lines.coarse, closed: closed);

  /// Where it is.
  final Rect box;
  final Path _close;
  final Path _far;

  /// A path counts in these parts of the world: a renderer may take lengths far below 1 for
  /// nothing.
  static const unit = 65536.0;

  /// The outline in [unit]s, with no more corners than can be seen while the world is [scale]
  /// pixels wide.
  Path at(double scale) => scale * _leastStep <= 0.5 ? _far : _close;

  static Path _pathOf(List<List<Offset>> lines, {required bool closed}) {
    final path = Path()..fillType = PathFillType.evenOdd;
    for (final line in lines) {
      path.addPolygon(line, closed);
    }
    return path;
  }
}

/// How far apart the corners of a coarse outline are at least.
const _leastStep = 1 / 4096;

/// A big town.
typedef PhotosWorldTown = ({Offset spot, String name, String german});

/// The shipped map of the world.
class PhotosWorld {
  PhotosWorld._(_Parsed parsed)
    : land = _shapes(parsed.land, closed: true),
      lakes = _shapes(parsed.lakes, closed: true),
      borders = _shapes(parsed.borders, closed: false),
      towns = parsed.towns;

  /// Reads the GeoJSON of the server, off the thread that draws.
  static Future<PhotosWorld> read(Uint8List geoJson) async =>
      PhotosWorld._(await compute(_parse, geoJson));

  /// The land, lakes included.
  final List<PhotosWorldShape> land;

  /// The lakes.
  final List<PhotosWorldShape> lakes;

  /// The borders between countries.
  final List<PhotosWorldShape> borders;

  /// The towns, the biggest first.
  final List<PhotosWorldTown> towns;

  static List<PhotosWorldShape> _shapes(
    List<_Lines> all, {
    required bool closed,
  }) => [for (final lines in all) PhotosWorldShape._(lines, closed: closed)];
}

typedef _Lines = ({
  Rect box,
  List<List<Offset>> fine,
  List<List<Offset>> coarse,
});

typedef _Parsed = ({
  List<_Lines> land,
  List<_Lines> lakes,
  List<_Lines> borders,
  List<PhotosWorldTown> towns,
});

_Parsed _parse(Uint8List bytes) {
  final file =
      utf8.decoder.fuse(json.decoder).convert(bytes)! as Map<String, Object?>;
  final features = {
    for (final feature in file['features']! as List<Object?>)
      if (feature case {'id': final String id}) id: feature,
  };
  List<Object?> coordinates(String id) => switch (features[id]) {
    {'geometry': {'coordinates': final List<Object?> all}} => all,
    _ => const [],
  };
  List<_Lines> polygons(String id) => [
    for (final rings in coordinates(id)) _linesOf(rings! as List<Object?>),
  ];
  List<Object?> names(String language) => switch (features['places']) {
    {'properties': final Map<String, Object?> all} =>
      all[language] as List<Object?>? ?? const [],
    _ => const [],
  };
  final english = names('en');
  final german = names('de');
  return (
    land: polygons('land'),
    lakes: polygons('lakes'),
    borders: [
      for (final line in coordinates('borders')) _linesOf([line]),
    ],
    towns: [
      for (final (index, place) in coordinates('places').indexed)
        (
          spot: _spotOf(place),
          name: '${english.elementAtOrNull(index) ?? ''}',
          german: '${german.elementAtOrNull(index) ?? ''}',
        ),
    ],
  );
}

Offset _spotOf(Object? position) {
  final [longitude, latitude, ...] = (position! as List<Object?>).cast<num>();
  return photosMapSpot(longitude.toDouble(), latitude.toDouble());
}

_Lines _linesOf(List<Object?> lines) {
  final spots = [
    for (final line in lines)
      [for (final position in line! as List<Object?>) _spotOf(position)],
  ];
  final all = spots.expand((line) => line);
  var box = all.first & Size.zero;
  for (final spot in all) {
    box = Rect.fromLTRB(
      spot.dx < box.left ? spot.dx : box.left,
      spot.dy < box.top ? spot.dy : box.top,
      spot.dx > box.right ? spot.dx : box.right,
      spot.dy > box.bottom ? spot.dy : box.bottom,
    );
  }
  List<Offset> scaled(List<Offset> line) => [
    for (final spot in line) spot * PhotosWorldShape.unit,
  ];
  return (
    box: box,
    fine: [for (final line in spots) scaled(line)],
    coarse: [for (final line in spots) scaled(_thinned(line))],
  );
}

/// [line] without the corners that are less than [_leastStep] from the one before; the last one
/// stays, so that lines that meet go on meeting.
List<Offset> _thinned(List<Offset> line) {
  final kept = [line.first];
  for (final spot in line.skip(1)) {
    if ((spot - kept.last).distance >= _leastStep) kept.add(spot);
  }
  if (kept.last != line.last) kept.add(line.last);
  return kept;
}
