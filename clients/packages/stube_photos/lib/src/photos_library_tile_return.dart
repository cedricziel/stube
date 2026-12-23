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

  /// Reads where the photo at the top of the grid sits, or null when the grid is
  /// not on screen or its top is still the month heading.
  PhotosLibraryPlace? Function()? capturePlace;

  /// The month the last grid showed, so the next one can tell that it changed.
  String? shownMonth;

  /// Scrolls the grid to its top. Returns false when it is there already and a
  /// newer month can be opened from it.
  bool Function()? backToTop;

  /// Where the grid was read before a refresh took it out of the tree. The next
  /// grid of the same month puts that photo back and clears it; the screen
  /// clears it when the person, the month or the outcome changes.
  PhotosLibraryPlace? place;

  /// Remembers the place of the grid on screen, if there is one, before the
  /// screen clears it. A grid that is not on screen leaves an earlier place alone.
  void keepPlace() {
    final capture = capturePlace;
    if (capture != null) place = capture();
  }

  /// The key one tile registers under.
  static String keyOf(PhotosTimelineBucketItem item) =>
      '${item.id}|${item.thumbV}';

  /// The photo id in a [keyOf] key, which changes with its thumbnail version.
  static String idOf(String key) => key.substring(0, key.lastIndexOf('|'));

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

/// The photo at the top of a Library grid and how far its row is scrolled, kept
/// across a refresh. It holds an id and an offset, no picture data.
class PhotosLibraryPlace {
  /// Creates a place for the photo [id] in [bucketKey].
  const PhotosLibraryPlace({
    required this.id,
    required this.rowOffset,
    required this.bucketKey,
    required this.scrollIdentity,
  });

  /// Creates a place at the end of [bucketKey], where someone who scrolled up
  /// into the month continues.
  const PhotosLibraryPlace.end({
    required this.bucketKey,
    required this.scrollIdentity,
  }) : id = null,
       rowOffset = 0;

  /// The photo's id, or null for the end of the month.
  final String? id;

  /// How far the top edge of the screen is below the top of the photo's row.
  final double rowOffset;

  /// The month the grid showed.
  final String bucketKey;

  /// The month navigation the grid belonged to.
  final int scrollIdentity;
}
