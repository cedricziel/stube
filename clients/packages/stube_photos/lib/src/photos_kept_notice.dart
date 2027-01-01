import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'texts/album_words.dart';
import 'texts/viewer_words.dart';

/// Whether the server ended the sign-in of [session], or the phone keeps no token for it. A
/// refusal of a fresh token is neither, so what is already shown may stay.
bool photosSignInEnded(AccountSession session) =>
    session.tokens.serverConfirmedRevocation ||
    session.tokens.lastRefreshFailure == RefreshFailure.noToken;

/// Set over an app that offers to sign in again itself, in one place over every page: notices
/// below it say what happened and offer no sign-in of their own.
class PhotosSignInElsewhere extends InheritedWidget {
  /// Creates it over [child].
  const PhotosSignInElsewhere({required super.child, super.key});

  /// Whether the app offers sign-in elsewhere.
  static bool of(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<PhotosSignInElsewhere>() !=
      null;

  /// What a notice says of a refused sign-in there; what to do is said by the app.
  static String whatHappened(BuildContext context) =>
      StubeTexts.ofScreen(context)
          .problem('urn:stube:problem:unauthenticated', title: '')
          .detail!;

  @override
  bool updateShouldNotify(PhotosSignInElsewhere oldWidget) => false;
}

/// A button of a [PhotosKeptNotice]; a null [onPressed] disables it.
typedef PhotosNoticeAction = ({String label, VoidCallback? onPressed});

/// Says why what is asked for could not be read, with the ways on below. It takes a line or two,
/// so that what was read before stays in view.
class PhotosKeptNotice extends StatelessWidget {
  /// Creates the notice.
  const PhotosKeptNotice({
    required this.message,
    this.isError = false,
    this.signIn,
    this.tryAgain,
    super.key,
  });

  /// Why.
  final String message;

  /// Whether something went wrong, rather than a sign-in being asked for.
  final bool isError;

  /// Signs in again.
  final PhotosNoticeAction? signIn;

  /// Asks the server again.
  final PhotosNoticeAction? tryAgain;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    var signIn = this.signIn;
    var message = this.message;
    if (signIn != null && PhotosSignInElsewhere.of(context)) {
      signIn = null;
      message = PhotosSignInElsewhere.whatHappened(context);
    }
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.start,
      spacing: tokens.space2,
      children: [
        Semantics(
          liveRegion: true,
          child: isError
              ? StubeMessageBlock.error(message: message)
              : StubeMessageBlock.info(message: message),
        ),
        Wrap(
          spacing: tokens.space2,
          runSpacing: tokens.space2,
          children: [
            if (signIn case final action?)
              FilledButton(
                onPressed: action.onPressed,
                child: Text(action.label),
              ),
            if (tryAgain case final action?)
              signIn == null
                  ? FilledButton.tonal(
                      onPressed: action.onPressed,
                      child: Text(action.label),
                    )
                  : TextButton(
                      onPressed: action.onPressed,
                      child: Text(action.label),
                    ),
          ],
        ),
      ],
    );
  }
}

/// What an open photo or video says when the server refused to read and the sign-in has not
/// ended.
class PhotosViewerRefusal extends StatelessWidget {
  /// Creates the refusal with its two ways on.
  const PhotosViewerRefusal({
    required this.onSignIn,
    required this.onTryAgain,
    super.key,
  });

  /// Starts sign-in again.
  final VoidCallback onSignIn;

  /// Asks the server again.
  final VoidCallback onTryAgain;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final words = AlbumWords.of(context);
    return SingleChildScrollView(
      padding: EdgeInsets.all(tokens.space4),
      child: PhotosKeptNotice(
        message: ViewerWords.of(context).signInToGoOn,
        signIn: (label: words.signInAgain, onPressed: onSignIn),
        tryAgain: (label: words.tryAgain, onPressed: onTryAgain),
      ),
    );
  }
}
