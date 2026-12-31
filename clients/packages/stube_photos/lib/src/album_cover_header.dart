import 'dart:math' as math;

import 'package:flutter/services.dart' show SystemUiOverlayStyle;
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'photos_album_cover.dart';

/// The top of an album on a phone: a bar, its cover as a big arch in the middle, and the title
/// below. As the pictures scroll, the cover and words leave and the bar takes the title.
class AlbumCoverHeader extends StatelessWidget {
  /// Creates the header.
  const AlbumCoverHeader({
    required this.title,
    required this.line,
    required this.cover,
    required this.backLabel,
    required this.backFocus,
    required this.onBack,
    required this.menu,
    this.share,
    this.selection,
    this.empty = false,
    super.key,
  });

  /// The album's title.
  final String title;

  /// The quiet line under it: dates and how many items there are.
  final String? line;

  /// The cover picture; without one the arch holds the photo icon.
  final ImageProvider? cover;

  /// Where the back arrow leads.
  final String backLabel;

  /// Focus of the back arrow.
  final FocusNode backFocus;

  /// Leaves the album.
  final VoidCallback onBack;

  /// Sharing the album, when the person may.
  final StubeBarAction? share;

  /// What lies behind "More actions".
  final List<StubeBarAction> menu;

  /// While photos are chosen: how many, and the way out, in place of the header's buttons.
  final ({String label, VoidCallback onClose, FocusNode? focus})? selection;

  /// Whether the album holds nothing, so the header is no higher than its words.
  final bool empty;

  static const _smallestArch = 96.0;

  /// The height of the bar it shrinks to, on a window with [padding] at the top.
  static double barHeight(double padding) => padding + kToolbarHeight;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final text = Theme.of(context).textTheme;
    final top = MediaQuery.paddingOf(context).top;
    final width = MediaQuery.sizeOf(context).width - 2 * tokens.space5;
    final scaler = MediaQuery.textScalerOf(context);
    double measure(String words, TextStyle? style, int lines) {
      final painter = TextPainter(
        text: TextSpan(text: words, style: style),
        textDirection: Directionality.of(context),
        textScaler: scaler,
        maxLines: lines,
      )..layout(maxWidth: width);
      final measured = painter.height;
      painter.dispose();
      return measured;
    }

    final words =
        measure(title, text.headlineSmall, 2) +
        (line == null ? 0 : measure(line!, text.bodyMedium, 3));
    // Large text needs the room, so the cover gives it up, and leaves where
    // only a stamp would be left. An empty album without a cover has none.
    final room =
        PhotosAlbumCover.archHeightFor(MediaQuery.sizeOf(context).height) /
        math.max(1, scaler.scale(1));
    final arch = (empty && cover == null) || room < _smallestArch ? null : room;
    return SliverPersistentHeader(
      pinned: true,
      delegate: _CoverDelegate(
        this,
        top: top,
        arch: arch,
        extent:
            barHeight(top) +
            (arch == null ? 0 : arch + tokens.space3) +
            words +
            tokens.space4,
      ),
    );
  }
}

class _CoverDelegate extends SliverPersistentHeaderDelegate {
  _CoverDelegate(
    this.header, {
    required this.top,
    required this.arch,
    required this.extent,
  });

  final AlbumCoverHeader header;
  final double top;
  final double? arch;
  final double extent;

  @override
  double get minExtent => AlbumCoverHeader.barHeight(top);

  @override
  double get maxExtent => extent;

  @override
  bool shouldRebuild(_CoverDelegate old) => true;

  @override
  Widget build(BuildContext context, double shrinkOffset, bool overlaps) {
    final theme = Theme.of(context);
    final tokens = theme.extension<StubeTokens>()!;
    final gone = (shrinkOffset / (maxExtent - minExtent)).clamp(0.0, 1.0);
    final collapsed = gone >= 1;
    // The title comes into the bar over the second half of the way.
    final bar = (gone * 2 - 1).clamp(0.0, 1.0);
    final colour = theme.colorScheme.onSurface;
    Widget words(String value, TextStyle? style, int lines) => Text(
      value,
      maxLines: lines,
      overflow: TextOverflow.ellipsis,
      textAlign: TextAlign.center,
      style: style?.copyWith(color: colour),
    );
    final share = header.share;
    final content = ClipRect(
      child: ColoredBox(
        color: theme.colorScheme.surface,
        child: Stack(
          fit: StackFit.expand,
          children: [
            if (!collapsed)
              Positioned(
                left: tokens.space5,
                right: tokens.space5,
                bottom: tokens.space4,
                // The words leave before they reach the buttons.
                child: Opacity(
                  opacity: (1 - gone * 2).clamp(0.0, 1.0),
                  child: Column(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      if (arch case final height?) ...[
                        PhotosAlbumCover.arch(
                          image: header.cover,
                          height: height,
                        ),
                        SizedBox(height: tokens.space3),
                      ],
                      Semantics(
                        header: true,
                        child: words(
                          header.title,
                          theme.textTheme.headlineSmall,
                          2,
                        ),
                      ),
                      if (header.line case final line?)
                        words(line, theme.textTheme.bodyMedium, 3),
                    ],
                  ),
                ),
              ),
            // The cover leaves under the bar.
            Positioned(
              left: 0,
              top: 0,
              right: 0,
              height: minExtent,
              child: ColoredBox(color: theme.colorScheme.surface),
            ),
            Positioned(
              left: tokens.space1,
              right: tokens.space1,
              top: top,
              height: kToolbarHeight,
              child: Row(
                children: [
                  if (header.selection case final selection?) ...[
                    IconButton(
                      focusNode: selection.focus,
                      tooltip: StubeTexts.ofScreen(context).cancel,
                      onPressed: selection.onClose,
                      icon: const Icon(Icons.close),
                    ),
                    Expanded(
                      child: Semantics(
                        liveRegion: true,
                        child: Text(
                          selection.label,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: theme.textTheme.titleLarge,
                        ),
                      ),
                    ),
                  ] else ...[
                    IconButton(
                      focusNode: header.backFocus,
                      tooltip: header.backLabel,
                      onPressed: header.onBack,
                      icon: const Icon(Icons.arrow_back),
                    ),
                    Expanded(
                      child: bar > 0
                          ? Opacity(
                              key: const ValueKey('album-cover-bar-title'),
                              opacity: bar,
                              child: Semantics(
                                header: true,
                                child: Text(
                                  header.title,
                                  maxLines: 1,
                                  overflow: TextOverflow.ellipsis,
                                  style: theme.textTheme.titleLarge,
                                ),
                              ),
                            )
                          : const SizedBox.shrink(),
                    ),
                  ],
                  if (share != null && header.selection == null)
                    IconButton(
                      focusNode: share.focusNode,
                      tooltip: share.label,
                      onPressed: share.onPressed,
                      icon: share.icon,
                    ),
                  if (header.menu.isNotEmpty && header.selection == null)
                    PopupMenuButton<VoidCallback>(
                      tooltip: StubeTexts.ofScreen(context).moreActions,
                      onSelected: (run) => run(),
                      itemBuilder: (context) => [
                        for (final action in header.menu)
                          PopupMenuItem<VoidCallback>(
                            value: action.onPressed,
                            enabled: action.onPressed != null,
                            child: Text(action.label),
                          ),
                      ],
                    ),
                ],
              ),
            ),
          ],
        ),
      ),
    );
    // Status bar icons for the surface behind them. Without saying which, Android keeps the
    // last ones.
    return KeyedSubtree(
      key: const ValueKey('album-cover-header'),
      child: AnnotatedRegion<SystemUiOverlayStyle>(
        value: theme.brightness == Brightness.dark
            ? SystemUiOverlayStyle.light
            : SystemUiOverlayStyle.dark,
        child: content,
      ),
    );
  }
}
