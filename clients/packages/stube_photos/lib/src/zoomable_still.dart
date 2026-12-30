import 'package:flutter/services.dart' show LogicalKeyboardKey;
import 'package:material_ui/material_ui.dart';

import 'photo_zoom_pivot.dart';
import 'texts/viewer_words.dart';

/// Local zoom and pan for a loaded album or search preview.
class ZoomableStill extends StatefulWidget {
  /// Creates a view keyed to the loaded image.
  const ZoomableStill({
    this.imageHeight,
    required super.key,
    required this.canZoom,
    this.previous,
    this.next,
    required this.child,
  });

  /// Height inside a scrolling album. Otherwise fills the available space.
  final double? imageHeight;

  /// Suspends gestures while the album confirms removal.
  final bool canZoom;

  /// Previous photo when swiping a fitted album still.
  final VoidCallback? previous;

  /// Next photo when swiping a fitted album still.
  final VoidCallback? next;

  /// The fitted image.
  final Widget child;

  @override
  State<ZoomableStill> createState() => _ZoomableStillState();
}

class _ZoomableStillState extends State<ZoomableStill> {
  Alignment? _pivot;

  Alignment _tapPivot = Alignment.center;

  void _toggle([Alignment at = Alignment.center]) => setState(() {
    _pivot = _pivot == null ? at : null;
  });

  void _pan(double dx, double dy) {
    final current = _pivot;
    if (current == null || !widget.canZoom) return;
    setState(() {
      _pivot = Alignment(
        (current.x + dx).clamp(-1.0, 1.0),
        (current.y + dy).clamp(-1.0, 1.0),
      );
    });
  }

  @override
  Widget build(BuildContext context) {
    final pivot = widget.canZoom ? _pivot : null;
    final image = LayoutBuilder(
      builder: (context, constraints) {
        final size = constraints.biggest;
        return GestureDetector(
          excludeFromSemantics: true,
          onDoubleTapDown: widget.canZoom
              ? (details) =>
                    _tapPivot = photoZoomPivot(details.localPosition, size)
              : null,
          onDoubleTap: widget.canZoom ? () => _toggle(_tapPivot) : null,
          onHorizontalDragEnd:
              pivot != null || (widget.previous == null && widget.next == null)
              ? null
              : (details) {
                  final velocity = details.primaryVelocity!;
                  if (velocity < 0) widget.next?.call();
                  if (velocity > 0) widget.previous?.call();
                },
          onPanUpdate: pivot == null
              ? null
              : (details) {
                  if (size.isEmpty) return;
                  _pan(
                    -2 * details.delta.dx / size.width,
                    -2 * details.delta.dy / size.height,
                  );
                },
          child: ClipRect(
            child: Transform.scale(
              scale: pivot == null ? 1 : 2,
              alignment: pivot ?? Alignment.center,
              child: widget.child,
            ),
          ),
        );
      },
    );
    final says = ViewerWords.of(context);
    return Column(
      children: [
        CallbackShortcuts(
          bindings: {
            if (pivot != null) ...{
              const SingleActivator(LogicalKeyboardKey.arrowLeft): () =>
                  _pan(-0.5, 0),
              const SingleActivator(LogicalKeyboardKey.arrowRight): () =>
                  _pan(0.5, 0),
              const SingleActivator(LogicalKeyboardKey.arrowUp): () =>
                  _pan(0, -0.5),
              const SingleActivator(LogicalKeyboardKey.arrowDown): () =>
                  _pan(0, 0.5),
            },
          },
          child: TextButton(
            onPressed: widget.canZoom ? _toggle : null,
            child: Text(pivot == null ? says.zoomIn : says.resetZoom),
          ),
        ),
        if (widget.imageHeight case final height?)
          SizedBox(height: height, width: double.infinity, child: image)
        else
          Expanded(child: SizedBox.expand(child: image)),
      ],
    );
  }
}
