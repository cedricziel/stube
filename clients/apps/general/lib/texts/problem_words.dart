import 'package:flutter/widgets.dart';
import 'package:stube_core/stube_core.dart' show StubeProblem;
import 'package:stube_ui/stube_ui.dart';

/// Why the server refused, in one line and in the language around [context]. What only the server
/// can say is quoted there, because it answers in English.
String problemWords(BuildContext context, StubeProblem problem) =>
    problemWordsIn(StubeLanguageScope.of(context), problem);

/// [problemWords] in [language].
String problemWordsIn(StubeLanguage language, StubeProblem problem) {
  // English shows the server's own words, except where they say nothing to a person.
  if (language == StubeLanguage.english &&
      problem.type != 'urn:stube:problem:unauthenticated') {
    return problem.detail ?? problem.title;
  }
  final (:title, :detail) = StubeTexts.inLanguage(language)
      .problem(problem.type, title: problem.title, detail: problem.detail);
  return detail == null ? title : '$title. $detail';
}
