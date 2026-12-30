import 'package:flutter/services.dart';

import '../texts/tasks_texts.dart';

final _marks = RegExp(r'^(?:\s*(?:[-*•]|\[[ xX]?\]))*\s*');

/// The text of each line that has some, without the marks of a list.
List<String> pastedTasks(String text) => [
  for (final line in text.split(RegExp(r'\r\n|\r|\n')))
    if (line.replaceFirst(_marks, '').trim() case final task
        when task.isNotEmpty)
      task,
];

/// Why these tasks cannot be added together, if they cannot.
String? pastedRefusal(TasksTexts says, List<String> tasks) {
  if (tasks.length > 100) {
    return says.tooManyTasks(tasks.length);
  }
  final long = tasks.indexWhere((task) => task.runes.length > 200);
  if (long < 0) return null;
  final start = String.fromCharCodes(tasks[long].runes.take(40));
  return says.taskTooLong(long + 1, start);
}

/// Keeps the line breaks of several pasted tasks and drops those of a single one.
class PastedTasksFormatter extends TextInputFormatter {
  /// Used by the field for one task.
  const PastedTasksFormatter();

  @override
  TextEditingValue formatEditUpdate(
    TextEditingValue oldValue,
    TextEditingValue newValue,
  ) {
    final text = newValue.text;
    if (!text.contains(RegExp(r'[\r\n]'))) return newValue;
    // What was typed before is a task of its own.
    final typed = oldValue.text;
    final after = typed.isNotEmpty && text.startsWith(typed)
        ? '$typed\n${text.substring(typed.length)}'
        : text;
    final pasted = pastedTasks(text).length > 1;
    final kept = pasted
        ? pastedTasks(after).join('\n')
        : text.replaceAll(RegExp(r'[\r\n]+'), ' ').trimRight();
    return TextEditingValue(
      text: kept,
      selection: TextSelection.collapsed(offset: kept.length),
    );
  }
}
