import 'package:flutter/widgets.dart';
import 'package:stube_core/stube_core.dart';

/// Takes focus back to one Library tile after a viewer closes by Back, and keeps the tile of a
/// photo shown beside the grid in view.
///
/// The grid registers each live tile's focus node and a way to scroll a tile
/// into view; the screen asks [show] once the viewer is gone.
class PhotosLibraryTileReturn {
  /// Changes when the grid viewport resizes, even behind the viewer.
  int viewportRevision = 0;

  /// The live tiles' focus nodes, by [keyOf].
  final Map<String, FocusNode> nodes = {};

  /// Scrolls the tile named by a [keyOf] key to its nearest edge when [jump]
  /// is true. Returns whether the tile was already fully visible.
  bool Function(String key, {required bool jump})? scrollTo;

  /// Whether no finger is on the list and it is not moving.
  bool Function()? isResting;

  /// Scrolls the list to its newest end.
  VoidCallback? backToTop;

  /// Scrolls the list to the heading of the month with this bucket key.
  ValueChanged<String>? showMonth;

  /// Scrolls the list by this many views; infinity reaches an end of it.
  ValueChanged<double>? scrollByViews;

  /// The key one tile registers under.
  static String keyOf(PhotosTimelineBucketItem item) =>
      '${item.id}|${item.thumbV}';

  /// Scrolls [item] into view after the next frame, and again once a tile that was not built has
  /// been laid out. The focus stays where it is.
  Future<void> reveal(
    PhotosTimelineBucketItem item, {
    required bool Function() valid,
  }) async {
    for (var pass = 0; pass < 2; pass++) {
      await WidgetsBinding.instance.endOfFrame;
      if (!valid() || (scrollTo?.call(keyOf(item), jump: true) ?? true)) return;
    }
  }

  /// Reveals [item] before focusing it unless [preserveOffsetAt] still
  /// matches the viewport in which the person opened it.
  ///
  /// It waits one frame first, so the pop's own focus restoration has run, and
  /// then looks at most three times, scrolling on the first two, since a tile
  /// that was not built has no node until the scroll has laid out. Returns
  /// false when [valid] turns false or the tile never appears; the caller then
  /// falls back to its safe target.
  Future<bool> show(
    PhotosTimelineBucketItem item, {
    int? preserveOffsetAt,
    required bool Function() valid,
  }) async {
    final key = keyOf(item);
    for (var pass = 0; pass < 3; pass++) {
      await WidgetsBinding.instance.endOfFrame;
      if (!valid()) return false;
      final shown =
          preserveOffsetAt == viewportRevision ||
          (scrollTo?.call(key, jump: pass < 2) ?? false);
      final node = nodes[key];
      if (shown && node != null) {
        // A tile that left the grid during the scroll has no node to focus.
        final attached = node.context?.mounted == true;
        if (!attached || !identical(nodes[key], node)) continue;
        node.requestFocus();
        return true;
      }
    }
    return false;
  }
}
