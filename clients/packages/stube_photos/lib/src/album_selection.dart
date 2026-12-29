import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'album_page.dart';
import 'album_removal_question.dart';
import 'owner_album_contents_view.dart' show AlbumInnerBack;
import 'photos_selection_action.dart';

/// The bar under an album's photos while some are being chosen: what can be done with them,
/// and the question before they leave the album. An action without a callback
/// is shown disabled.
class AlbumSelectionBar extends StatelessWidget {
  /// Creates the bar. The ZIP action is offered only with a [saveLabel].
  const AlbumSelectionBar({
    required this.removing,
    required this.onKeep,
    this.onAdd,
    this.onRemove,
    this.onSave,
    this.shares = false,
    this.onShare,
    this.saveLabel,
    this.question,
    this.onConfirm,
    this.problem,
    this.hint,
    this.cancelFocus,
    super.key,
  });

  /// Puts the chosen photos into another album.
  final VoidCallback? onAdd;

  /// Asks to take them out of this album.
  final VoidCallback? onRemove;

  /// Whether this device shares copies.
  final bool shares;

  /// Shares them; without it a shown action is disabled.
  final VoidCallback? onShare;

  /// Saves them as a ZIP, under [saveLabel].
  final VoidCallback? onSave;

  /// What the ZIP action is called on this device.
  final String? saveLabel;

  /// Asked before the removal; it replaces the actions.
  final String? question;

  /// Whether the removal is running.
  final bool removing;

  /// Removes, after [question].
  final VoidCallback? onConfirm;

  /// Keeps the photos in the album, closing [question].
  final VoidCallback onKeep;

  /// Why the last removal failed.
  final String? problem;

  /// Why an action is missing.
  final String? hint;

  /// Focus of the question's Cancel button.
  final FocusNode? cancelFocus;

  @override
  Widget build(BuildContext context) {
    final inset = AlbumPage.inset(context);
    final Widget content;
    if (question case final question? when onConfirm != null) {
      content = AlbumRemovalQuestion(
        question: question,
        removing: removing,
        error: problem,
        cancelFocus: cancelFocus,
        onCancel: onKeep,
        onRemove: onConfirm!,
      );
    } else {
      content = Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          if (hint case final hint?) Padding(padding: inset, child: Text(hint)),
          StubeSelectionActions(
            actions: [
              if (shares) photosSelectionAction('Share', onShare),
              photosSelectionAction('Add to album', onAdd),
              photosSelectionAction('Remove from album', onRemove),
              if (saveLabel case final label?)
                photosSelectionAction(label, onSave),
            ],
          ),
        ],
      );
    }
    // Large text on a small phone must not push the photos off the screen.
    return StubeSelecting(
      child: SafeArea(
        top: false,
        child: ConstrainedBox(
          constraints: BoxConstraints(
            maxHeight: MediaQuery.sizeOf(context).height * 0.5,
          ),
          child: SingleChildScrollView(child: content),
        ),
      ),
    );
  }
}

/// The page that chooses the album the selected photos go into.
class AlbumPickerPage extends StatelessWidget {
  /// Creates the page around the album picker [child].
  const AlbumPickerPage({
    required this.title,
    required this.back,
    required this.child,
    super.key,
  });

  /// How many photos are being added.
  final String title;

  /// Closes the picker's name editor before the page.
  final AlbumInnerBack back;

  /// The album list that offers destinations.
  final Widget child;

  @override
  Widget build(BuildContext context) => PopScope<void>(
    canPop: false,
    onPopInvokedWithResult: (didPop, _) {
      if (!didPop && !back.close()) Navigator.of(context).pop();
    },
    child: Scaffold(
      appBar: AppBar(title: Text('Add $title')),
      body: SafeArea(child: SingleChildScrollView(child: child)),
    ),
  );
}
