import 'dart:async';

import 'package:flutter/gestures.dart' show DragStartBehavior;
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

/// The handle at the end edge of the one list, dragged to reach any month.
///
/// It shows while the list scrolls, so that at rest it takes no tap from a
/// tile. It has no semantics: a screen reader goes to a month by name.
class PhotosLibraryTimelineHandle extends StatefulWidget {
  /// Creates the handle of the list scrolled by [controller].
  const PhotosLibraryTimelineHandle({
    required this.controller,
    required this.changes,
    required this.monthAt,
    required this.onMoving,
    super.key,
  });

  /// How long the handle rests before the list counts as still.
  static const rest = Duration(milliseconds: 200);

  /// How long the handle stays after the list last moved.
  static const linger = Duration(seconds: 2);

  /// The list's scroll position.
  final ScrollController controller;

  /// Notifies when the list's size may have changed without a scroll.
  final Listenable changes;

  /// Names the month at a list offset.
  final String? Function(double offset) monthAt;

  /// Told when the handle starts moving, and when it rests or is released.
  final ValueChanged<bool> onMoving;

  @override
  State<PhotosLibraryTimelineHandle> createState() =>
      _PhotosLibraryTimelineHandleState();
}

class _PhotosLibraryTimelineHandleState
    extends State<PhotosLibraryTimelineHandle> {
  static const _size = kMinInteractiveDimension;

  Timer? _rest;
  Timer? _linger;
  bool _shown = false;
  bool _dragging = false;

  /// The room the handle's top edge can move in.
  double _track = 0;
  double _startY = 0;
  double _startTop = 0;

  @override
  void initState() {
    super.initState();
    widget.controller.addListener(_show);
  }

  @override
  void didUpdateWidget(PhotosLibraryTimelineHandle oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (identical(oldWidget.controller, widget.controller)) return;
    oldWidget.controller.removeListener(_show);
    widget.controller.addListener(_show);
  }

  @override
  void dispose() {
    widget.controller.removeListener(_show);
    _rest?.cancel();
    _linger?.cancel();
    super.dispose();
  }

  void _show() {
    _linger?.cancel();
    _linger = Timer(PhotosLibraryTimelineHandle.linger, () {
      if (!_dragging) setState(() => _shown = false);
    });
    if (!_shown) setState(() => _shown = true);
  }

  /// How far down the list the view is, from 0 to 1.
  double _fraction(ScrollPosition position) {
    final range = position.maxScrollExtent - position.minScrollExtent;
    return ((position.pixels - position.minScrollExtent) / range).clamp(0, 1);
  }

  void _start(DragStartDetails details) {
    _startY = details.globalPosition.dy;
    _startTop = _fraction(widget.controller.position) * _track;
    setState(() => _dragging = true);
    _moved();
  }

  void _update(DragUpdateDetails details) {
    final position = widget.controller.position;
    final top = (_startTop + details.globalPosition.dy - _startY).clamp(
      0.0,
      _track,
    );
    _moved();
    widget.controller.jumpTo(
      position.minScrollExtent +
          top / _track * (position.maxScrollExtent - position.minScrollExtent),
    );
  }

  void _moved() {
    widget.onMoving(true);
    _rest?.cancel();
    _rest = Timer(
      PhotosLibraryTimelineHandle.rest,
      () => widget.onMoving(false),
    );
  }

  void _end() {
    _rest?.cancel();
    widget.onMoving(false);
    setState(() => _dragging = false);
    _show();
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final tokens = theme.extension<StubeTokens>()!;
    return SafeArea(
      child: ExcludeSemantics(
        child: LayoutBuilder(
          builder: (context, constraints) => ListenableBuilder(
            listenable: Listenable.merge([widget.controller, widget.changes]),
            builder: (context, _) {
              _track = constraints.maxHeight - _size;
              if (!widget.controller.hasClients) return const SizedBox.shrink();
              final position = widget.controller.position;
              // A list of under two screens is quicker to scroll.
              if (_track <= 0 ||
                  !position.hasContentDimensions ||
                  position.maxScrollExtent - position.minScrollExtent <=
                      position.viewportDimension) {
                return const SizedBox.shrink();
              }
              final fraction = _fraction(position);
              final alignment = AlignmentDirectional(1, fraction * 2 - 1);
              final month = _dragging
                  ? widget.monthAt(
                      position.pixels + fraction * _track + _size / 2,
                    )
                  : null;
              return Stack(
                children: [
                  if (month != null)
                    Align(
                      alignment: alignment,
                      child: Padding(
                        padding: EdgeInsetsDirectional.only(
                          start: tokens.space5,
                          end: _size + tokens.space2,
                        ),
                        child: _label(theme, tokens, month),
                      ),
                    ),
                  Align(
                    // Keeps its gesture while the label comes and goes.
                    key: const ValueKey('handle'),
                    alignment: alignment,
                    child: _handle(context, theme, tokens),
                  ),
                ],
              );
            },
          ),
        ),
      ),
    );
  }

  Widget _label(ThemeData theme, StubeTokens tokens, String month) => Material(
    color: theme.colorScheme.inverseSurface,
    borderRadius: BorderRadius.circular(tokens.radiusMd),
    child: Padding(
      padding: EdgeInsets.symmetric(
        horizontal: tokens.space4,
        vertical: tokens.space2,
      ),
      child: Text(
        month,
        key: const ValueKey('photos-library-timeline-label'),
        style: theme.textTheme.titleMedium?.copyWith(
          color: theme.colorScheme.onInverseSurface,
        ),
      ),
    ),
  );

  Widget _handle(BuildContext context, ThemeData theme, StubeTokens tokens) {
    return MouseRegion(
      opaque: false,
      hitTestBehavior: HitTestBehavior.translucent,
      onHover: (_) => _show(),
      child: IgnorePointer(
        ignoring: !_shown,
        child: AnimatedOpacity(
          opacity: _shown ? 1 : 0,
          duration: MediaQuery.disableAnimationsOf(context)
              ? Duration.zero
              : tokens.motion.base,
          child: GestureDetector(
            key: const ValueKey('photos-library-timeline-handle'),
            behavior: HitTestBehavior.opaque,
            dragStartBehavior: DragStartBehavior.down,
            onVerticalDragStart: _start,
            onVerticalDragUpdate: _update,
            onVerticalDragEnd: (_) => _end(),
            onVerticalDragCancel: _end,
            child: SizedBox.square(
              dimension: _size,
              child: Align(
                alignment: AlignmentDirectional.centerEnd,
                child: Material(
                  color: theme.colorScheme.primary,
                  borderRadius: BorderRadiusDirectional.horizontal(
                    start: Radius.circular(tokens.radiusFull),
                  ),
                  child: SizedBox(
                    width: tokens.space8,
                    height: _size,
                    child: Icon(
                      Icons.unfold_more,
                      size: tokens.iconMd,
                      color: theme.colorScheme.onPrimary,
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}
