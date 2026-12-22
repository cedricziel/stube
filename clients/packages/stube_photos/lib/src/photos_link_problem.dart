import 'package:flutter/widgets.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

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
    // The server answers a missing item and one this account can't see alike.
    if (problem.status == 404 || problem.status == 403) {
      return StubeEmptyState(
        title: 'Not found',
        description:
            "This $thing isn't available in this household. It may have been "
            'deleted, or belong to someone else.',
      );
    }
    return StubeProblemView(problem: problem, onRetry: onRetry, now: now);
  }
}
