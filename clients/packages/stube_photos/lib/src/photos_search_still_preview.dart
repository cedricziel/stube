import 'package:flutter/services.dart' show LogicalKeyboardKey;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'photos_library_thumbnail_loader.dart';
import 'photos_search_retry_after.dart';
import 'texts/viewer_words.dart';
import 'zoomable_still.dart';

/// One still result of a Photos search, full screen, with Back and local zoom
/// (photos-online-search group 8).
///
/// It shows the `preview` rendition of one asset that a search found, read through the search
/// screen's own loader. It has no timeline item, month, pager, count, video, original, share
/// or neighbour, and a hit has no `thumb_v`, so no version is sent. The loader, and with it the
/// bytes, the decoded image and the 429 deadline, belong to the search screen's generation, never
/// to this widget: closing it keeps nothing, and reopening the same asset does not reset a wait.
class PhotosSearchStillPreview extends StatelessWidget {
  /// Creates the preview of [item], titled [title], read through [loader].
  const PhotosSearchStillPreview({
    required this.title,
    required this.item,
    required this.loader,
    required this.onRetry,
    this.now,
    super.key,
  });

  /// What the person searched for found: the result's title.
  final String title;

  /// The asset, keyed by id; it carries no version.
  final PhotosTimelineBucketItem item;

  /// The screen's preview loader, one asset at a time.
  final PhotosLibraryThumbnailLoader loader;

  /// Asks again for this asset; the loader holds it back until a 429 wait is over.
  final VoidCallback onRetry;

  /// The clock a Retry-After is judged by; defaults to [DateTime.now].
  final DateTime Function()? now;

  @override
  Widget build(BuildContext context) =>
      StubeTranslated(child: Builder(builder: _page));

  Widget _page(BuildContext context) => CallbackShortcuts(
    bindings: {
      const SingleActivator(
        LogicalKeyboardKey.escape,
        includeRepeats: false,
      ): () {
        if (ModalRoute.isCurrentOf(context) == true) {
          Navigator.of(context).maybePop();
        }
      },
    },
    child: Focus(autofocus: true, child: _preview()),
  );

  Widget _preview() => Scaffold(
    appBar: AppBar(title: Text(title)),
    body: ListenableBuilder(
      listenable: loader,
      builder: (context, _) {
        final image = loader.imageFor(item);
        if (image != null) {
          return ZoomableStill(
            key: ObjectKey(image),
            canZoom: true,
            child: Image(
              image: image,
              fit: BoxFit.contain,
              semanticLabel: title,
            ),
          );
        }
        return switch (loader.failureFor(item)) {
          final PhotosThumbnailRetryable failure => StubeScrollWhenTall(
            child: Semantics(
              liveRegion: true,
              container: true,
              child: StubeProblemView(
                problem: _problemOf(failure, (now ?? DateTime.now)()),
                // English keeps the stand-in's own words.
                words:
                    failure.problem == null &&
                        StubeTranslated.languageOf(context) !=
                            StubeLanguage.english
                    ? ViewerWords.of(context).problem(ViewerProblem.preview)
                    : null,
                onRetry: onRetry,
                now: now ?? DateTime.now,
              ),
            ),
          ),
          _ => StubeLoading(label: ViewerWords.of(context).loadingPhoto),
        };
      },
    ),
  );

  /// The server's problem, or a stand-in for a transport failure, with only what is left of its
  /// wait: reopening after Back shows the remaining time, not the whole of it again.
  static StubeProblem _problemOf(
    PhotosThumbnailRetryable failure,
    DateTime now,
  ) {
    final problem =
        failure.problem ??
        const StubeProblem(
          type: 'about:blank',
          title: 'Something went wrong',
          status: 500,
        );
    final retryAt = failure.retryAt;
    final left = retryAt?.difference(now);
    return StubeProblem(
      type: problem.type,
      title: problem.title,
      status: problem.status,
      detail: problem.detail,
      extensions: problem.extensions,
      retryAfter: left == null
          ? null
          : clampRetryAfter(left < Duration.zero ? Duration.zero : left),
    );
  }
}
