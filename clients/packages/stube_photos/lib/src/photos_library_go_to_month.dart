import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'photos_library_visibility.dart';
import 'texts/library_words.dart';

/// The bar's **Go to month**, shown while the Library under [title] has a list.
class PhotosLibraryGoToMonthAction extends StatelessWidget {
  /// Creates the action of the Library that writes to [title].
  const PhotosLibraryGoToMonthAction({required this.title, super.key});

  /// The host's side of the Library.
  final PhotosLibraryMonthName title;

  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: title.goToMonth,
    builder: (context, open, _) => open == null
        ? const SizedBox.shrink()
        : IconButton(
            tooltip: LibraryWords.of(context).goToMonth,
            onPressed: open,
            icon: const Icon(Icons.calendar_month_outlined),
          ),
  );
}

/// Asks for a year and then one of its [months], bucket keys newest first.
///
/// [onSheet] is told the route of the sheet on screen, so that the caller can
/// take it away with the data it lists.
Future<String?> choosePhotosLibraryMonth(
  BuildContext context,
  List<String> months, {
  required ValueChanged<ModalRoute<Object?>> onSheet,
}) async {
  final localizations = MaterialLocalizations.of(context);
  Future<String?> ask(
    String title,
    List<String> choices,
    String Function(String) labelOf,
  ) => showStubeChoiceSheet<String, String>(
    context: context,
    title: title,
    choices: choices,
    labelOf: labelOf,
    row: (context, choice) {
      final sheet = ModalRoute.of(context)!;
      // The year sheet rebuilds as it leaves, after the next one is up.
      if (sheet.isCurrent) onSheet(sheet);
      return ListTile(
        title: Text(labelOf(choice)),
        onTap: () => Navigator.pop(context, choice),
      );
    },
  );
  String yearLabel(String year) =>
      localizations.formatYear(DateTime(int.parse(year)));

  final year = await ask(LibraryWords.of(context).goToMonth, [
    ...{for (final key in months) key.substring(0, 4)},
  ], yearLabel);
  if (year == null || !context.mounted) return null;
  return ask(yearLabel(year), [
    for (final key in months)
      if (key.startsWith(year)) key,
  ], (key) => localizations.formatMonthYear(DateTime.parse('$key-01')));
}
