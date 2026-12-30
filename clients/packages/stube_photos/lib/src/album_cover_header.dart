import 'dart:math' as math;

import 'package:flutter/services.dart' show SystemUiOverlayStyle;
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

/// The top of an album on a phone: its cover edge to edge with the title on it, which shrinks
/// into a bar with the title as the pictures scroll.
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

  /// The cover picture; without one the header is a plain accent surface.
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

  /// The height with the cover in full view, at ordinary text sizes.
  static const height = 250.0;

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
    return SliverPersistentHeader(
      pinned: true,
      delegate: _CoverDelegate(
        this,
        top: top,
        // Large text gets the room it needs below the buttons.
        extent: math.max(
          empty && cover == null ? 0 : height,
          barHeight(top) + tokens.space2 + words + tokens.space4,
        ),
      ),
    );
  }
}

class _CoverDelegate extends SliverPersistentHeaderDelegate {
  _CoverDelegate(this.header, {required this.top, required this.extent});

  final AlbumCoverHeader header;
  final double top;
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
    final shade = Color(tokens.colors.media);
    final gone = (shrinkOffset / (maxExtent - minExtent)).clamp(0.0, 1.0);
    final collapsed = gone >= 1;
    final picture = collapsed ? null : header.cover;
    // The bar comes in over the second half of the way.
    final bar = (gone * 2 - 1).clamp(0.0, 1.0);
    // The buttons change once the surface behind them is nearly there, so
    // they are readable all the way.
    final onBar = bar >= 0.75;
    final low = header.empty && header.cover == null;
    final onPicture = picture != null
        ? Color(tokens.colors.onMedia)
        : low
        ? theme.colorScheme.onSurface
        : theme.colorScheme.onPrimaryContainer;
    final colour = onBar ? theme.colorScheme.onSurface : onPicture;
    final backing = shade.withValues(
      alpha: picture != null && !onBar ? 0.6 : 0,
    );
    final button = IconButton.styleFrom(
      foregroundColor: colour,
      disabledForegroundColor: colour.withValues(alpha: 0.6),
      backgroundColor: backing,
      disabledBackgroundColor: backing,
    );
    Widget words(String value, TextStyle? style, int lines, Color colour) =>
        Text(
          value,
          maxLines: lines,
          overflow: TextOverflow.ellipsis,
          style: style?.copyWith(color: colour),
        );
    BoxDecoration fade(double from, double to) => BoxDecoration(
      gradient: LinearGradient(
        begin: Alignment.topCenter,
        end: Alignment.bottomCenter,
        colors: [
          shade.withValues(alpha: from),
          shade.withValues(alpha: to),
        ],
      ),
    );
    final share = header.share;
    final content = ClipRect(
      child: ColoredBox(
        color: collapsed || low
            ? theme.colorScheme.surface
            : theme.colorScheme.primaryContainer,
        child: Stack(
          fit: StackFit.expand,
          children: [
            if (picture != null) ...[
              Image(
                image: picture,
                fit: BoxFit.cover,
                gaplessPlayback: true,
                errorBuilder: (_, _, _) => const SizedBox.shrink(),
              ),
              // Only the status bar lies on a band; each button has a disc.
              Positioned(
                left: 0,
                top: 0,
                right: 0,
                height: top + tokens.space2,
                child: DecoratedBox(
                  key: const ValueKey('album-cover-top-shade'),
                  decoration: fade(0.45, 0),
                ),
              ),
            ],
            if (!collapsed)
              Positioned(
                left: 0,
                right: 0,
                bottom: 0,
                // The words leave before they reach the buttons.
                child: Opacity(
                  opacity: (1 - gone * 2).clamp(0.0, 1.0),
                  child: Column(
                    mainAxisSize: MainAxisSize.min,
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      if (picture != null)
                        SizedBox(
                          height: tokens.space10,
                          child: DecoratedBox(decoration: fade(0, 0.7)),
                        ),
                      DecoratedBox(
                        decoration: picture != null
                            ? fade(0.7, 0.85)
                            : const BoxDecoration(),
                        child: Padding(
                          padding: EdgeInsets.only(
                            left: tokens.space5,
                            right: tokens.space5,
                            bottom: tokens.space4,
                          ),
                          child: Column(
                            crossAxisAlignment: CrossAxisAlignment.start,
                            children: [
                              Semantics(
                                header: true,
                                child: words(
                                  header.title,
                                  theme.textTheme.headlineSmall,
                                  2,
                                  onPicture,
                                ),
                              ),
                              if (header.line case final line?)
                                words(
                                  line,
                                  theme.textTheme.bodyMedium,
                                  3,
                                  onPicture,
                                ),
                            ],
                          ),
                        ),
                      ),
                    ],
                  ),
                ),
              ),
            if (bar > 0)
              Positioned.fill(
                child: ColoredBox(
                  color: theme.colorScheme.surface.withValues(alpha: bar),
                ),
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
                      style: button,
                      onPressed: selection.onClose,
                      icon: const Icon(Icons.close),
                    ),
                    Expanded(
                      child: Align(
                        alignment: AlignmentDirectional.centerStart,
                        child: DecoratedBox(
                          decoration: BoxDecoration(
                            color: backing,
                            borderRadius: BorderRadius.circular(tokens.space4),
                          ),
                          child: Padding(
                            padding: EdgeInsets.symmetric(
                              horizontal: tokens.space3,
                            ),
                            child: Semantics(
                              liveRegion: true,
                              child: words(
                                selection.label,
                                theme.textTheme.titleLarge,
                                1,
                                colour,
                              ),
                            ),
                          ),
                        ),
                      ),
                    ),
                  ] else ...[
                    IconButton(
                      focusNode: header.backFocus,
                      tooltip: header.backLabel,
                      style: button,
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
                                child: words(
                                  header.title,
                                  theme.textTheme.titleLarge,
                                  1,
                                  theme.colorScheme.onSurface,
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
                      style: button,
                      onPressed: share.onPressed,
                      icon: share.icon,
                    ),
                  if (header.menu.isNotEmpty && header.selection == null)
                    PopupMenuButton<VoidCallback>(
                      tooltip: StubeTexts.ofScreen(context).moreActions,
                      iconColor: colour,
                      style: button,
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
    // Light status bar icons while the picture is behind them, else what the surface needs.
    // Without saying which, Android keeps the last ones.
    final lightIcons =
        (picture != null && bar < 0.5) || theme.brightness == Brightness.dark;
    return KeyedSubtree(
      key: const ValueKey('album-cover-header'),
      child: AnnotatedRegion<SystemUiOverlayStyle>(
        value: lightIcons
            ? SystemUiOverlayStyle.light
            : SystemUiOverlayStyle.dark,
        child: content,
      ),
    );
  }
}
