import 'dart:math' as math;

import 'package:material_ui/material_ui.dart';

import 'photos_map_view.dart';
import 'photos_world.dart';

/// The names of towns as they are drawn, kept from frame to frame.
class PhotosWorldNames {
  /// Creates the names in [style], with an edge of [halo] that keeps them apart from borders.
  PhotosWorldNames({
    required this.style,
    required this.halo,
    required this.scaler,
  });

  /// Their type and colour.
  final TextStyle style;

  /// The colour around the letters.
  final Color halo;

  /// The text size of the person.
  final TextScaler scaler;

  static const _most = 400;
  final _drawn = <String, ({TextPainter edge, TextPainter name})>{};

  ({TextPainter edge, TextPainter name}) _of(String name) {
    if (_drawn.length >= _most && !_drawn.containsKey(name)) dispose();
    TextPainter laidOut(TextStyle style) => TextPainter(
      text: TextSpan(text: name, style: style),
      textDirection: TextDirection.ltr,
      textScaler: scaler,
      maxLines: 1,
    )..layout();
    return _drawn[name] ??= (
      edge: laidOut(
        style.copyWith(
          foreground: Paint()
            ..style = PaintingStyle.stroke
            ..strokeWidth = 3
            ..strokeJoin = StrokeJoin.round
            ..color = halo,
        ),
      ),
      name: laidOut(style),
    );
  }

  /// Lets go of what was drawn.
  void dispose() {
    for (final (:edge, :name) in _drawn.values) {
      edge.dispose();
      name.dispose();
    }
    _drawn.clear();
  }
}

/// Draws the part of the world that a view shows.
class PhotosWorldPainter extends CustomPainter {
  /// Creates the painter.
  const PhotosWorldPainter({
    required this.world,
    required this.view,
    required this.names,
    required this.german,
    required this.taken,
    required this.sea,
    required this.land,
    required this.line,
  });

  /// The map.
  final PhotosWorld world;

  /// What is shown of it.
  final PhotosMapView view;

  /// How towns are written.
  final PhotosWorldNames names;

  /// Whether towns have their German names.
  final bool german;

  /// Where the clusters are, which no name may run into.
  final List<Rect> taken;

  /// The colour of water.
  final Color sea;

  /// The colour of land.
  final Color land;

  /// The colour of borders.
  final Color line;

  @override
  void paint(Canvas canvas, Size size) {
    final water = Paint()..color = sea;
    canvas
      ..clipRect(Offset.zero & size)
      ..drawRect(Offset.zero & size, water);
    final scale = view.scale;
    final seen = view.seen(size);
    const unit = PhotosWorldShape.unit;
    final ground = Paint()..color = land;
    final border = Paint()
      ..color = line
      ..style = PaintingStyle.stroke
      ..strokeWidth = unit / scale;
    // The world goes on past the 180th meridian, so a copy of it may lie on either side.
    for (var copy = seen.left.floor(); copy < seen.right; copy++) {
      final here = seen.translate(-copy.toDouble(), 0);
      void draw(List<PhotosWorldShape> shapes, Paint paint) {
        for (final shape in shapes) {
          // Smaller than half a pixel, nobody sees it.
          if (shape.box.longestSide * scale > 0.5 && shape.box.overlaps(here)) {
            canvas.drawPath(shape.at(scale), paint);
          }
        }
      }

      canvas
        ..save()
        ..translate(-here.left * scale, -here.top * scale)
        ..scale(scale / unit);
      draw(world.land, ground);
      // The map ends before the South Pole, and everything beyond its edge is land.
      if (here.bottom > 1) {
        canvas.drawRect(
          Rect.fromLTRB(0, unit, unit, here.bottom * unit),
          ground,
        );
      }
      draw(world.lakes, water);
      draw(world.borders, border);
      canvas.restore();
    }
    _name(canvas, size);
  }

  /// Names towns, the biggest first, where there is room. A far view tries only the biggest.
  void _name(Canvas canvas, Size size) {
    final full = [...taken];
    final tried = (12 * math.pow(2.1, view.zoom)).round();
    for (final town in world.towns.take(tried)) {
      final at = view.onScreen(town.spot, size);
      if (!(Offset.zero & size).contains(at)) continue;
      final (:edge, :name) = names._of(
        german && town.german.isNotEmpty ? town.german : town.name,
      );
      final box = Rect.fromCenter(
        center: at,
        width: name.width + 12,
        height: name.height,
      );
      if (full.any(box.overlaps)) continue;
      full.add(box);
      final corner = at - Offset(name.width / 2, name.height / 2);
      edge.paint(canvas, corner);
      name.paint(canvas, corner);
    }
  }

  @override
  bool shouldRepaint(PhotosWorldPainter old) =>
      old.world != world ||
      old.view != view ||
      old.names != names ||
      old.german != german ||
      old.taken != taken ||
      old.sea != sea ||
      old.land != land ||
      old.line != line;
}
