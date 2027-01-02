import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'texts/viewer_words.dart';

/// Asks before something leaves an album, for the photo viewer and the video page.
class AlbumRemovalQuestion extends StatelessWidget {
  /// Asks [question]. [error] says why the last try failed.
  const AlbumRemovalQuestion({
    required this.question,
    required this.removing,
    required this.onCancel,
    required this.onRemove,
    this.error,
    this.cancelFocus,
    super.key,
  });

  /// What is asked.
  final String question;

  /// Whether the removal is running.
  final bool removing;

  /// Keeps it in the album.
  final VoidCallback onCancel;

  /// Takes it out.
  final VoidCallback onRemove;

  /// Why it was not removed.
  final String? error;

  /// Focus of the Cancel button.
  final FocusNode? cancelFocus;

  @override
  Widget build(BuildContext context) {
    final says = ViewerWords.of(context);
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    return SafeArea(
      child: Padding(
        padding: EdgeInsets.symmetric(
          horizontal: tokens.space5,
          vertical: tokens.space2,
        ),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Text(question, style: Theme.of(context).textTheme.bodyStrong),
            if (error case final error?)
              Semantics(liveRegion: true, child: Text(error)),
            if (removing)
              StubeLoading(label: says.removing)
            else
              Wrap(
                alignment: WrapAlignment.end,
                children: [
                  TextButton(
                    focusNode: cancelFocus,
                    onPressed: onCancel,
                    child: Text(says.cancel),
                  ),
                  TextButton(onPressed: onRemove, child: Text(says.remove)),
                ],
              ),
          ],
        ),
      ),
    );
  }
}
