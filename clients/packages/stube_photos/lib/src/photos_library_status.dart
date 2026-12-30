import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'photos_library_failure.dart';
import 'photos_library_filter.dart';
import 'texts/library_words.dart';

/// What the Library has to say instead of photos.
///
/// The caller maps server problems to a variant; this file only decides how
/// each variant looks and which of them may offer a retry.
sealed class PhotosLibraryStatus {
  const PhotosLibraryStatus();
}

/// The Library is loading.
final class PhotosLibraryLoading extends PhotosLibraryStatus {
  /// Creates the loading status.
  const PhotosLibraryLoading();
}

/// The Library loaded and holds no photos.
final class PhotosLibraryEmpty extends PhotosLibraryStatus {
  /// Creates the empty status.
  const PhotosLibraryEmpty();
}

/// Photos is turned off for this household.
final class PhotosLibraryDisabled extends PhotosLibraryStatus {
  /// Creates the disabled status.
  const PhotosLibraryDisabled();
}

/// The server refused access; asking again would not change the answer.
final class PhotosLibraryDenied extends PhotosLibraryStatus {
  /// Creates the denied status for [problem].
  const PhotosLibraryDenied(this.problem);

  /// The refusal the server sent.
  final StubeProblem problem;
}

/// A failure that can succeed later.
final class PhotosLibraryRetryable extends PhotosLibraryStatus {
  /// Creates the retryable status for [problem].
  const PhotosLibraryRetryable(this.problem);

  /// The failure the server sent.
  final StubeProblem problem;
}

/// The Library is larger than the app shows; asking again would not help.
final class PhotosLibraryTooLarge extends PhotosLibraryStatus {
  /// Creates the too-large status for [problem].
  const PhotosLibraryTooLarge(this.problem);

  /// The limit the server reported.
  final StubeProblem problem;
}

/// Shows a [PhotosLibraryStatus] with the shared state components.
///
/// Only [PhotosLibraryRetryable] offers a retry, and only when [onRetry] is set.
class PhotosLibraryStatusView extends StatelessWidget {
  /// Creates the view for [status].
  const PhotosLibraryStatusView({
    required this.status,
    this.onRetry,
    this.onOpenBackup,
    this.now,
    super.key,
  });

  /// What to show.
  final PhotosLibraryStatus status;

  /// Repeats the failed request; used only by [PhotosLibraryRetryable].
  final VoidCallback? onRetry;

  /// Leads to the phone's backup; used only by [PhotosLibraryEmpty], and null where none can start.
  final VoidCallback? onOpenBackup;

  /// Clock for the Retry-After countdown; apps use wall time.
  final DateTime Function()? now;

  @override
  Widget build(BuildContext context) => _status(LibraryWords.of(context));

  Widget _status(LibraryWords says) => switch (status) {
    PhotosLibraryLoading() => StubeLoading(label: says.loading),
    PhotosLibraryEmpty() => StubeEmptyState(
      title: says.nothingIn(PhotosLibraryFilter.all),
      icon: 'photos',
      description: says.emptyMeaning,
      action: onOpenBackup == null
          ? null
          : FilledButton(onPressed: onOpenBackup, child: Text(says.backUp)),
    ),
    PhotosLibraryDisabled() => StubeEmptyState(
      title: says.turnedOff,
      icon: 'lock',
      description: says.turnedOffMeaning,
    ),
    PhotosLibraryDenied(:final problem) ||
    PhotosLibraryTooLarge(:final problem) => _problem(says, problem),
    PhotosLibraryRetryable(:final problem) => _problem(says, problem, onRetry),
  };

  Widget _problem(
    LibraryWords says,
    StubeProblem problem, [
    VoidCallback? retry,
  ]) => StubeProblemView(
    problem: problem,
    words: problem is LibraryProblem ? says.problem(problem.fault) : null,
    onRetry: retry,
    now: now ?? DateTime.now,
  );
}
