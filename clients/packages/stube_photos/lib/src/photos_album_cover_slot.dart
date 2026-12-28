import 'package:flutter/rendering.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';

import 'photos_library_thumbnail_loader.dart';

/// Gives [builder] a cover picture while its place is on screen or within one
/// screen of it, and null otherwise, so a long list keeps only those decoded.
///
/// A picture that arrives rebuilds this cover alone.
class PhotosAlbumCoverSlot extends StatefulWidget {
  /// A place for the cover [item] that [loader] reads.
  const PhotosAlbumCoverSlot({
    super.key,
    required this.loader,
    required this.item,
    required this.waiting,
    required this.builder,
  });

  /// Where the picture comes from.
  final PhotosLibraryThumbnailLoader loader;

  /// The cover's asset.
  final PhotosTimelineBucketItem item;

  /// Whether the server asked for a pause, so nothing new is requested.
  final bool waiting;

  /// Draws the cover; the picture is null until there is one to show.
  final Widget Function(BuildContext context, ImageProvider? image) builder;

  @override
  State<PhotosAlbumCoverSlot> createState() => _PhotosAlbumCoverSlotState();
}

class _PhotosAlbumCoverSlotState extends State<PhotosAlbumCoverSlot> {
  ScrollPosition? _position;
  ImageProvider? _image;
  bool _near = false;
  bool _scheduled = false;

  /// Where the list was scrolled when this cover last looked.
  double _lookedAt = 0;

  @override
  void initState() {
    super.initState();
    widget.loader.addListener(_schedule);
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    // A turned or resized window moves covers without any scrolling.
    MediaQuery.sizeOf(context);
    final position = Scrollable.maybeOf(context)?.position;
    if (!identical(position, _position)) {
      _position?.removeListener(_scrolled);
      _position = position?..addListener(_scrolled);
    }
    _schedule();
  }

  @override
  void didUpdateWidget(PhotosAlbumCoverSlot oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (!identical(oldWidget.loader, widget.loader)) {
      oldWidget.loader.removeListener(_schedule);
      widget.loader.addListener(_schedule);
      _image = null;
    } else if (oldWidget.item.id != widget.item.id) {
      oldWidget.loader.release(oldWidget.item);
      _image = null;
    }
    _schedule();
  }

  @override
  void dispose() {
    _position?.removeListener(_scrolled);
    widget.loader
      ..removeListener(_schedule)
      ..release(widget.item);
    super.dispose();
  }

  /// The margin is a screen, so a quarter of one can pass unchecked. A long
  /// list would otherwise measure every cover on every frame.
  void _scrolled() {
    final position = _position!;
    if (!position.hasViewportDimension ||
        (position.pixels - _lookedAt).abs() >= position.viewportDimension / 4) {
      _schedule();
    }
  }

  /// Looks again once this frame has laid out.
  void _schedule() {
    if (_scheduled) return;
    _scheduled = true;
    WidgetsBinding.instance
      ..addPostFrameCallback((_) => _look())
      ..ensureVisualUpdate();
  }

  void _look() {
    _scheduled = false;
    if (!mounted) return;
    if (_position case final position? when position.hasPixels) {
      _lookedAt = position.pixels;
    }
    final near = _isNear();
    final loader = widget.loader;
    if (near && !widget.waiting) {
      loader.demand(widget.item);
    } else if (!near && _near) {
      loader.release(widget.item);
    }
    _near = near;
    final image = near && loader.failureFor(widget.item) == null
        ? loader.imageFor(widget.item)
        : null;
    if (!identical(image, _image)) setState(() => _image = image);
  }

  bool _isNear() {
    final box = context.findRenderObject();
    if (box is! RenderBox || !box.attached || !box.hasSize) return false;
    final position = _position;
    final viewport = RenderAbstractViewport.maybeOf(box);
    if (position == null ||
        viewport == null ||
        !position.hasPixels ||
        !position.hasViewportDimension) {
      return true;
    }
    final top = viewport.getOffsetToReveal(box, 0).offset;
    final screen = position.viewportDimension;
    return top + box.size.height > position.pixels - screen &&
        top < position.pixels + 2 * screen;
  }

  @override
  Widget build(BuildContext context) => widget.builder(context, _image);
}
