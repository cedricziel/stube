import 'package:flutter/services.dart' show LogicalKeyboardKey;
import 'package:material_ui/material_ui.dart';

import '../theme/tokens.dart';
import 'stube_filter_field.dart';
import 'stube_scaffold.dart';

/// Shows loaded choices above the keyboard. Three or more get a local filter.
/// The row pops the sheet with the result of the action the person chose.
Future<R?> showStubeChoiceSheet<T, R>({
  required BuildContext context,
  required String title,
  required List<T> choices,
  required String Function(T) labelOf,
  required String filterLabel,
  required String clearTooltip,
  required String emptyMessage,
  required Widget Function(BuildContext, T) row,
}) => showModalBottomSheet<R>(
  context: context,
  showDragHandle: true,
  isScrollControlled: true,
  useSafeArea: true,
  builder: (context) => Padding(
    padding: EdgeInsets.only(bottom: MediaQuery.viewInsetsOf(context).bottom),
    child: _Choices<T>(
      title: title,
      choices: choices,
      labelOf: labelOf,
      filterLabel: filterLabel,
      clearTooltip: clearTooltip,
      emptyMessage: emptyMessage,
      row: row,
    ),
  ),
);

class _Choices<T> extends StatefulWidget {
  const _Choices({
    required this.title,
    required this.choices,
    required this.labelOf,
    required this.filterLabel,
    required this.clearTooltip,
    required this.emptyMessage,
    required this.row,
  });

  final String title;
  final List<T> choices;
  final String Function(T) labelOf;
  final String filterLabel;
  final String clearTooltip;
  final String emptyMessage;
  final Widget Function(BuildContext, T) row;

  @override
  State<_Choices<T>> createState() => _ChoicesState<T>();
}

class _ChoicesState<T> extends State<_Choices<T>> {
  final _filter = TextEditingController();

  @override
  void dispose() {
    _filter.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final query = _filter.text.trim().toLowerCase();
    final matches = widget.choices
        .where((choice) => widget.labelOf(choice).toLowerCase().contains(query))
        .toList();
    return CallbackShortcuts(
      bindings: {
        if (_filter.text.isNotEmpty)
          const SingleActivator(LogicalKeyboardKey.escape): () =>
              setState(_filter.clear),
      },
      child: StubeSheet(
        title: widget.title,
        children: <Widget>[
          Flexible(
            child: ListView(
              shrinkWrap: true,
              children: <Widget>[
                if (widget.choices.length > 2)
                  Padding(
                    padding: EdgeInsets.all(tokens.space4),
                    child: StubeFilterField(
                      label: widget.filterLabel,
                      clearTooltip: widget.clearTooltip,
                      controller: _filter,
                      onChanged: () => setState(() {}),
                    ),
                  ),
                if (matches.isEmpty)
                  Padding(
                    padding: EdgeInsets.all(tokens.space4),
                    child: Semantics(
                      liveRegion: true,
                      child: Text(widget.emptyMessage),
                    ),
                  ),
                for (final choice in matches)
                  KeyedSubtree(
                    key: ValueKey(choice),
                    child: widget.row(context, choice),
                  ),
              ],
            ),
          ),
        ],
      ),
    );
  }
}
