import 'dart:math' as math;
import 'dart:ui' show Offset, Rect, Size;

/// How wide the world is at zoom 0.
const _tile = 256.0;

/// The latitude where the square of Web Mercator ends.
const _edge = 85.0511287798066;

/// What stays free around an area that is zoomed to.
const _margin = 72.0;

double _wrap(double x) => x - x.floorToDouble();

/// How wide the world is at [zoom], in logical pixels.
double photosMapScale(double zoom) => _tile * math.pow(2, zoom);

/// Where a place is in the square world: 0 to 1 from the 180th meridian east, and from the top
/// down.
Offset photosMapSpot(double longitude, double latitude) {
  final angle = latitude.clamp(-_edge, _edge) * math.pi / 180;
  return Offset(
    (longitude + 180) / 360,
    0.5 - math.log(math.tan(math.pi / 4 + angle / 2)) / (2 * math.pi),
  );
}

/// The latitude at [y]; the edges of the map stand for the poles, which it does not reach.
double _latitudeAt(double y) {
  if (y <= 0) return 90;
  if (y >= 1) return -90;
  final n = math.pi * (1 - 2 * y);
  return math.atan((math.exp(n) - math.exp(-n)) / 2) * 180 / math.pi;
}

/// A box of the world in degrees. One that crosses the 180th meridian has its west east of its
/// east.
class PhotosMapArea {
  const PhotosMapArea._(this._west, this._south, this._east, this._north);

  /// Reads `west,south,east,north`; null for anything else.
  static PhotosMapArea? tryParse(String text) {
    final sides = [for (final side in text.split(',')) double.tryParse(side)];
    return switch (sides) {
      [final west?, final south?, final east?, final north?] => PhotosMapArea._(
        west,
        south,
        east,
        north,
      ),
      _ => null,
    };
  }

  final double _west;
  final double _south;
  final double _east;
  final double _north;

  Size get _extent => Size(
    _wrap((_east - _west) / 360),
    photosMapSpot(0, _south).dy - photosMapSpot(0, _north).dy,
  );

  /// How many pixels its longer side has at the closest zoom.
  double get closestExtent =>
      _extent.longestSide * photosMapScale(PhotosMapView.maxZoom);
}

/// What a map shows: the [centre] as a spot of the world, and how close it is. One step of the
/// [zoom] doubles the scale.
class PhotosMapView {
  /// Creates the view; [settledIn] makes it one that a map can show.
  const PhotosMapView(this.centre, this.zoom);

  /// The spot in the middle.
  final Offset centre;

  /// How close it is.
  final double zoom;

  /// Closer than this, the coast of the shipped map is no longer where it is in the world.
  static const maxZoom = 10.0;

  /// The zoom at which the whole world fits the width, so that no place is on the map twice.
  static double leastZoom(Size size) =>
      math.min(math.log(math.max(size.width, 1) / _tile) / math.ln2, maxZoom);

  /// How wide the world is, in pixels.
  double get scale => photosMapScale(zoom);

  /// The part of the world that a map of [size] shows. It goes on past 0 and 1.
  Rect seen(Size size) => Rect.fromCenter(
    center: centre,
    width: size.width / scale,
    height: size.height / scale,
  );

  /// The nearest view that a map of [size] can show.
  PhotosMapView settledIn(Size size) {
    final zoom = this.zoom.clamp(leastZoom(size), maxZoom);
    final half = size.height / photosMapScale(zoom) / 2;
    return PhotosMapView(
      Offset(
        _wrap(centre.dx),
        half >= 0.5 ? 0.5 : centre.dy.clamp(half, 1 - half),
      ),
      zoom,
    );
  }

  /// Where [spot] is on a map of [size], in the copy of the world that is nearest to the middle.
  Offset onScreen(Offset spot, Size size) => Offset(
    size.width / 2 + (_wrap(spot.dx - centre.dx + 0.5) - 0.5) * scale,
    size.height / 2 + (spot.dy - centre.dy) * scale,
  );

  /// The view after a finger dragged the map by [pixels].
  PhotosMapView moved(Offset pixels, Size size) =>
      PhotosMapView(centre - pixels / scale, zoom).settledIn(size);

  /// Zooms by [steps] and keeps what is at [focus], in pixels from the middle, where it is.
  PhotosMapView zoomed(double steps, Size size, {Offset focus = Offset.zero}) {
    final to = (zoom + steps).clamp(leastZoom(size), maxZoom);
    return PhotosMapView(
      centre + focus * (1 / scale - 1 / photosMapScale(to)),
      to,
    ).settledIn(size);
  }

  /// The view that shows all of [area] as large as it fits a map of [size].
  static PhotosMapView fitting(PhotosMapArea area, Size size) {
    final extent = area._extent;
    double fits(double share, double room) =>
        math.log(math.max(room - 2 * _margin, _tile / 4) / _tile / share) /
        math.ln2;
    return PhotosMapView(
      Offset(
        photosMapSpot(area._west, 0).dx + extent.width / 2,
        photosMapSpot(0, area._north).dy + extent.height / 2,
      ),
      // One spot has no extent, and fits at any zoom.
      math.min(
        fits(extent.width, size.width),
        fits(extent.height, size.height),
      ),
    ).settledIn(size);
  }

  /// The view on the way [to] another one, the short way around the world.
  PhotosMapView toward(PhotosMapView to, double t) => PhotosMapView(
    centre +
        Offset(
              _wrap(to.centre.dx - centre.dx + 0.5) - 0.5,
              to.centre.dy - centre.dy,
            ) *
            t,
    zoom + (to.zoom - zoom) * t,
  );

  /// The clusters to ask for. The server groups photos by a grid of `2^(zoom + 2)` cells along
  /// the world; the cells asked for are 1.2 to 2.4 pictures wide. The box ends where cells end:
  /// a cell that is only partly in it would count only some of its photos.
  ({String bbox, int zoom}) question(Size size) {
    final asked = math.max(0, (zoom - 0.75).round());
    final cells = math.pow(2, asked + 2).toDouble();
    final box = seen(size);
    double first(double edge) => (edge * cells).floorToDouble() / cells;
    double last(double edge) => (edge * cells).ceilToDouble() / cells;
    final west = first(box.left);
    final east = last(box.right);
    final whole = east - west >= 1;
    final right = _wrap(east);
    final sides = [
      whole ? -180.0 : _wrap(west) * 360 - 180,
      _latitudeAt(last(box.bottom)),
      whole ? 180.0 : (right == 0 ? 1 : right) * 360 - 180,
      _latitudeAt(first(box.top)),
    ];
    return (
      bbox: sides.map((side) => side.toStringAsFixed(7)).join(','),
      zoom: asked,
    );
  }
}
