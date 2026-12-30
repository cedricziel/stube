import 'package:flutter/widgets.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'texts/viewer_words.dart';

/// Why an album, photo, video or clip isn't shown.
class PhotosLinkProblem extends StatelessWidget {
  /// Creates the view for [problem].
  const PhotosLinkProblem({
    required this.thing,
    required this.problem,
    required this.onRetry,
    this.now = DateTime.now,
    super.key,
  });

  /// `album`, `photo`, `video` or `clip`.
  final String thing;

  /// What the server answered.
  final StubeProblem problem;

  /// Reads it again, when that can help.
  final VoidCallback onRetry;

  /// The clock a wait is counted by.
  final DateTime Function() now;

  @override
  Widget build(BuildContext context) {
    final says = ViewerWords.of(context);
    // The server answers a missing item and one this account can't see alike.
    if (problem.status == 404 || problem.status == 403) {
      return StubeEmptyState(
        title: says.notFound,
        description: says.notFoundWhy(thing),
      );
    }
    return StubeScrollWhenTall(
      child: ViewerProblemView(problem: problem, onRetry: onRetry, now: now),
    );
  }
}

/// A [StubeProblemView] that words the app's own [ViewerProblem]s in the language of the page.
class ViewerProblemView extends StatelessWidget {
  /// Creates the view for [problem].
  const ViewerProblemView({
    required this.problem,
    required this.onRetry,
    this.now = DateTime.now,
    super.key,
  });

  /// What failed.
  final StubeProblem problem;

  /// Tries it again.
  final VoidCallback onRetry;

  /// The clock a wait is counted by.
  final DateTime Function() now;

  @override
  Widget build(BuildContext context) => StubeProblemView(
    problem: problem,
    words: switch (problem) {
      final ViewerProblem own => ViewerWords.of(context).problem(own),
      _ => null,
    },
    onRetry: onRetry,
    now: now,
  );
}
