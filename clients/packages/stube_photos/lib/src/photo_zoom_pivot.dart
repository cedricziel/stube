import 'package:material_ui/material_ui.dart';

/// Keeps the zoom pivot inside the preview and relative to its size.
Alignment photoZoomPivot(Offset point, Size size) {
  if (size.isEmpty) return Alignment.center;
  return Alignment(
    (2 * point.dx / size.width - 1).clamp(-1.0, 1.0),
    (2 * point.dy / size.height - 1).clamp(-1.0, 1.0),
  );
}
