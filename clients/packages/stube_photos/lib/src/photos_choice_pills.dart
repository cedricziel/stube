import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'photos_new_mark.dart';

/// One line of pills choosing what a tab shows, the chosen one in the bar's
/// soft accent. It scrolls where the line is too narrow, so far that the chosen
/// pill is in view.
class PhotosChoicePills<T> extends StatefulWidget {
  /// Creates the line.
  const PhotosChoicePills({
    required this.choices,
    required this.selected,
    required this.label,
    required this.onSelected,
    this.icon,
    this.newCount,
    super.key,
  });

  /// What can be chosen, in order.
  final List<T> choices;

  /// The pill shown as chosen.
  final T selected;

  /// The words on a choice.
  final String Function(T choice) label;

  /// The icon before the words, by its name in the shared set.
  final String? Function(T choice)? icon;

  /// How many things behind a choice are new, shown after its words.
  final int Function(T choice)? newCount;

  /// Null while the choice cannot change.
  final ValueChanged<T>? onSelected;

  @override
  State<PhotosChoicePills<T>> createState() => _PhotosChoicePillsState<T>();
}

class _PhotosChoicePillsState<T> extends State<PhotosChoicePills<T>> {
  final _scroll = ScrollController();
  final _pills = <T, GlobalKey>{};
  bool? _wrapped;

  @override
  void initState() {
    super.initState();
    _showChosen();
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final wrapped = stubeLargeText(context);
    // Back on one line, the row starts at its beginning again.
    if (_wrapped == true && !wrapped) _showChosen();
    _wrapped = wrapped;
  }

  @override
  void didUpdateWidget(PhotosChoicePills<T> oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.selected != widget.selected) _showChosen();
  }

  @override
  void dispose() {
    _scroll.dispose();
    super.dispose();
  }

  void _showChosen() {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      final pill = _pills[widget.selected]?.currentContext?.findRenderObject();
      if (pill == null || !_scroll.hasClients) return;
      // Only this line scrolls, never the page around it.
      for (final policy in const [
        ScrollPositionAlignmentPolicy.keepVisibleAtEnd,
        ScrollPositionAlignmentPolicy.keepVisibleAtStart,
      ]) {
        _scroll.position.ensureVisible(pill, alignmentPolicy: policy);
      }
    });
  }

  @override
  Widget build(BuildContext context) {
    final PhotosChoicePills<T>(
      :choices,
      :selected,
      :label,
      :icon,
      :newCount,
      :onSelected,
    ) = widget;
    final theme = Theme.of(context);
    final tokens = theme.extension<StubeTokens>()!;
    final scheme = theme.colorScheme;
    final pills = <Widget>[
      for (final choice in choices)
        ChoiceChip(
          key: _pills.putIfAbsent(choice, GlobalKey.new),
          label: switch (newCount?.call(choice)) {
            final count? when count > 0 => Row(
              mainAxisSize: MainAxisSize.min,
              children: [Text(label(choice)), PhotosNewCount(count)],
            ),
            _ => Text(label(choice)),
          },
          avatar: switch (icon?.call(choice)) {
            final name? => StubeIcon(name),
            null => null,
          },
          selected: choice == selected,
          showCheckmark: false,
          // A slim pill; the tap target around it stays full size.
          shape: const StadiumBorder(),
          padding: EdgeInsets.symmetric(horizontal: tokens.space2),
          selectedColor: scheme.primaryContainer,
          labelStyle: theme.textTheme.labelLarge?.copyWith(
            color: choice == selected
                ? scheme.onPrimaryContainer
                : scheme.onSurface,
          ),
          materialTapTargetSize: MaterialTapTargetSize.padded,
          onSelected: onSelected == null ? null : (_) => onSelected(choice),
        ),
    ];
    final padding = EdgeInsets.symmetric(horizontal: tokens.space5);
    // At large text a pill past the edge would be cut off, so they take more lines.
    if (stubeLargeText(context)) {
      // From the start, where the page's title and text are.
      return Container(
        alignment: AlignmentDirectional.centerStart,
        padding: padding,
        child: Wrap(spacing: tokens.space2, children: pills),
      );
    }
    return SingleChildScrollView(
      controller: _scroll,
      scrollDirection: Axis.horizontal,
      padding: padding,
      child: Row(spacing: tokens.space2, children: pills),
    );
  }
}
