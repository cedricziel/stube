import 'package:material_ui/material_ui.dart';

import '../texts/stube_language.dart';
import '../theme/tokens.dart';
import 'stube_filter_field.dart';
import 'stube_scaffold.dart';
import 'stube_sheet_route.dart';

/// Shows loaded choices above the keyboard. Three or more get a local filter,
/// unless there is no [filterLabel].
/// The row pops the sheet with the result of the action the person chose.
/// [titleOf] words the title in place of [title] while the sheet is open, so it follows a change
/// of language.
Future<R?> showStubeChoiceSheet<T, R>({
  required BuildContext context,
  required String title,
  String Function(BuildContext)? titleOf,
  required List<T> choices,
  required String Function(T) labelOf,
  String? filterLabel,
  String clearTooltip = '',
  String emptyMessage = '',
  required Widget Function(BuildContext, T) row,
}) => Navigator.of(context).push(
  StubeSheetRoute<R>(
    context: context,
    handle: true,
    builder: (context) => StubeTranslated(
      child: Padding(
        padding: EdgeInsets.only(
          bottom: MediaQuery.viewInsetsOf(context).bottom,
        ),
        child: _Choices<T>(
          title: title,
          titleOf: titleOf,
          choices: choices,
          labelOf: labelOf,
          filterLabel: filterLabel,
          clearTooltip: clearTooltip,
          emptyMessage: emptyMessage,
          row: row,
        ),
      ),
    ),
  ),
);

class _Choices<T> extends StatefulWidget {
  const _Choices({
    required this.title,
    required this.titleOf,
    required this.choices,
    required this.labelOf,
    required this.filterLabel,
    required this.clearTooltip,
    required this.emptyMessage,
    required this.row,
  });

  final String title;
  final String Function(BuildContext)? titleOf;
  final List<T> choices;
  final String Function(T) labelOf;
  final String? filterLabel;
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
    return StubeFilterField.withEscape(
      controller: _filter,
      onChanged: () => setState(() {}),
      child: StubeSheet(
        title: widget.titleOf?.call(context) ?? widget.title,
        children: <Widget>[
          Flexible(
            child: ListView(
              shrinkWrap: true,
              children: <Widget>[
                if (widget.filterLabel != null && widget.choices.length > 2)
                  Padding(
                    padding: EdgeInsets.all(tokens.space4),
                    child: StubeFilterField(
                      label: widget.filterLabel!,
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
