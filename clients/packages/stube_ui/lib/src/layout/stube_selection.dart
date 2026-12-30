import 'package:material_ui/material_ui.dart';

import '../texts/stube_texts.dart';
import '../theme/tokens.dart';

/// Lets the frame around a page know that the page is selecting, so that it puts its own top bar
/// and navigation away. [StubeScaffold] provides it.
class StubeSelectionHost extends InheritedWidget {
  /// Creates the scope around a frame's pages.
  const StubeSelectionHost({
    required this.changed,
    required super.child,
    super.key,
  });

  /// Told 1 when a page starts selecting and -1 when it ends.
  final ValueChanged<int> changed;

  @override
  bool updateShouldNotify(StubeSelectionHost oldWidget) => false;
}

/// Wraps a page's selection chrome; while it is on screen the frame shows none of its own.
class StubeSelecting extends StatefulWidget {
  /// Creates the marker around [child].
  const StubeSelecting({required this.child, super.key});

  /// The selection's own bar or actions.
  final Widget child;

  @override
  State<StubeSelecting> createState() => _StubeSelectingState();
}

class _StubeSelectingState extends State<StubeSelecting> {
  StubeSelectionHost? _host;
  var _shown = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _host = context.dependOnInheritedWidgetOfExactType<StubeSelectionHost>();
    // A page kept behind another one says nothing.
    _show(TickerMode.valuesOf(context).enabled);
  }

  @override
  void dispose() {
    _show(false);
    super.dispose();
  }

  void _show(bool shown) {
    final host = _host;
    if (host == null || shown == _shown) return;
    _shown = shown;
    // The frame is above this page and may be building now.
    WidgetsBinding.instance
      ..addPostFrameCallback((_) => host.changed(shown ? 1 : -1))
      ..ensureVisualUpdate();
  }

  @override
  Widget build(BuildContext context) => widget.child;
}

/// The top bar while things are selected: close, or back, and how many.
class StubeSelectionBar extends StatelessWidget {
  /// Creates the bar.
  const StubeSelectionBar({
    required this.label,
    required this.onClose,
    this.back = false,
    this.closeFocus,
    super.key,
  });

  /// How many are selected, in words.
  final String label;

  /// Ends the selection, or with [back] returns to it.
  final VoidCallback onClose;

  /// Whether this leaves a step of the selection, not the selection.
  final bool back;

  /// Focus of the close button.
  final FocusNode? closeFocus;

  @override
  Widget build(BuildContext context) => StubeSelecting(
    // Its own height, so that it can stand in any column.
    child: SizedBox(
      height: kToolbarHeight + MediaQuery.paddingOf(context).top,
      child: AppBar(
        automaticallyImplyLeading: false,
        leading: IconButton(
          focusNode: closeFocus,
          tooltip: back
              ? StubeTexts.ofScreen(context).back
              : StubeTexts.ofScreen(context).cancel,
          onPressed: onClose,
          icon: Icon(back ? Icons.arrow_back : Icons.close),
        ),
        titleSpacing: 0,
        title: Semantics(liveRegion: true, child: Text(label)),
      ),
    ),
  );
}

/// One thing to do with a selection.
class StubeSelectionAction {
  /// Creates the action.
  const StubeSelectionAction({
    required this.label,
    required this.icon,
    required this.onPressed,
    String? visibleLabel,
    String? shortLabel,
  }) : visibleLabel = visibleLabel ?? label,
       shortLabel = shortLabel ?? visibleLabel ?? label;

  /// Its full name, which a screen reader and the More menu say.
  final String label;

  /// What stands under the icon.
  final String visibleLabel;

  /// What stands there where [visibleLabel] does not fit.
  final String shortLabel;

  /// The icon above the words.
  final IconData icon;

  /// Does it; null while it cannot be done.
  final VoidCallback? onPressed;
}

/// The actions of a selection, in one row at the bottom: an icon over a short label, and what does
/// not fit under "More". Never a second row.
class StubeSelectionActions extends StatelessWidget {
  /// Creates the row, in the order of [actions].
  const StubeSelectionActions({required this.actions, super.key});

  /// What can be done.
  final List<StubeSelectionAction> actions;

  static const _minWidth = 64.0;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final style = Theme.of(context).textTheme.labelMedium;
    final more = StubeTexts.ofScreen(context).more;
    final scaler = MediaQuery.textScalerOf(context);
    final direction = Directionality.of(context);
    double width(String words) {
      final painter = TextPainter(
        text: TextSpan(text: words, style: style),
        textDirection: direction,
        textScaler: scaler,
        maxLines: 1,
      )..layout();
      final measured = painter.width;
      painter.dispose();
      return measured + 2 * tokens.space3 > _minWidth
          ? measured + 2 * tokens.space3
          : _minWidth;
    }

    return SafeArea(
      top: false,
      child: LayoutBuilder(
        builder: (context, constraints) {
          final room = constraints.maxWidth;
          double sum(Iterable<String> words) =>
              words.fold(0, (total, each) => total + width(each));
          final short = sum(actions.map((a) => a.visibleLabel)) > room;
          String words(StubeSelectionAction action) =>
              short ? action.shortLabel : action.visibleLabel;
          var shown = actions.length;
          if (sum(actions.map(words)) > room) {
            var used = width(more);
            shown = 0;
            for (final action in actions) {
              used += width(words(action));
              if (used > room) break;
              shown++;
            }
          }
          return Row(
            mainAxisAlignment: MainAxisAlignment.spaceEvenly,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              for (final action in actions.take(shown))
                Flexible(
                  child: _button(
                    context,
                    action.icon,
                    words(action),
                    action.label,
                    action.onPressed,
                  ),
                ),
              if (shown < actions.length)
                Flexible(
                  child: PopupMenuButton<VoidCallback>(
                    tooltip: more,
                    onSelected: (run) => run(),
                    itemBuilder: (context) => [
                      for (final action in actions.skip(shown))
                        PopupMenuItem<VoidCallback>(
                          value: action.onPressed,
                          enabled: action.onPressed != null,
                          child: Text(action.label),
                        ),
                    ],
                    child: _face(
                      context,
                      const Icon(Icons.more_horiz),
                      Text(more),
                    ),
                  ),
                ),
            ],
          );
        },
      ),
    );
  }

  Widget _face(BuildContext context, Widget icon, Widget words) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    return ConstrainedBox(
      constraints: const BoxConstraints(minWidth: _minWidth),
      child: Padding(
        padding: EdgeInsets.symmetric(vertical: tokens.space2),
        child: Column(mainAxisSize: MainAxisSize.min, children: [icon, words]),
      ),
    );
  }

  Widget _button(
    BuildContext context,
    IconData icon,
    String words,
    String label,
    VoidCallback? onPressed,
  ) {
    final style = Theme.of(context).textTheme.labelMedium;
    return TextButton(
      style: TextButton.styleFrom(
        padding: EdgeInsets.zero,
        textStyle: style,
        minimumSize: Size.zero,
        tapTargetSize: MaterialTapTargetSize.shrinkWrap,
      ),
      onPressed: onPressed,
      child: _face(
        context,
        Icon(icon),
        Text(
          words,
          semanticsLabel: words == label ? null : label,
          maxLines: 1,
          overflow: TextOverflow.ellipsis,
        ),
      ),
    );
  }
}
