import 'package:stube_core/stube_core.dart';

import '../media/stube_media_grid.dart' show StubeMediaItem;
import '../states/stube_toast.dart' show StubeToastKind;
import 'stube_texts.dart';

/// The shared screens in English.
class EnglishTexts extends StubeTexts {
  /// Creates the texts.
  const EnglishTexts();

  @override
  String get close => 'Close';
  @override
  String get connectToYours => 'Connect to your Stube';
  @override
  String get haveInvitation => 'I have an invitation link';
  @override
  String get sendAsGuest => 'Send a file as a guest';

  @override
  String get findYourStube => 'Find your Stube';
  @override
  String get addressIntro =>
      'Type the address you use at home. Whoever set up Stube can tell you.';
  @override
  String get serverAddress => 'Server address';
  @override
  String get connect => 'Connect';
  @override
  String get connecting => 'Connecting…';
  @override
  String get savedServers => 'Saved servers';
  @override
  String get filterServers => 'Filter servers';
  @override
  String get clearServerFilter => 'Clear server filter';
  @override
  String get noMatchingServers => 'No matching servers';
  @override
  String copy(String what) => 'Copy $what';

  @override
  String get useInvitation => 'Use your invitation';
  @override
  String get invitationIntro =>
      'Paste the link you were sent. You join in your browser.';
  @override
  String get invitationLink => 'Invitation link';
  @override
  String get openInvitation => 'Open invitation';
  @override
  String get opening => 'Opening…';
  @override
  String get notAnInvitation =>
      "That isn't an invitation link. Paste the whole link.";
  @override
  String get browserNotOpened => "Couldn't open your browser. Try again.";
  @override
  String get joinedComeBack =>
      "When you've joined, come back here and sign in.";

  @override
  String get untrustedCertificate =>
      "This server's security certificate can't be trusted.";
  @override
  String get notConnected => "Couldn't connect to this server. Try again.";
  @override
  String addServerProblem(AddServerProblem problem, String? server) =>
      switch (problem) {
        AddServerProblem.storageFailed =>
          "Couldn't save ${server ?? 'this server'} on this phone. Try again.",
        AddServerProblem.httpsRequired =>
          'This address is not secure. Use one that starts with https://.',
        AddServerProblem.notAStubeServer => 'No Stube server answered at this address. Check the spelling and try again.',
        AddServerProblem.signInConfigurationInvalid => 'This server answered, but its sign-in setup is not valid, so the app cannot trust it.',
        AddServerProblem.unreachable => 'The app could not reach this server. Check the address and your connection, then try again.',
      };

  @override
  String get usePublicAddress => 'Use the server’s public address?';
  @override
  String get youEntered => 'You entered:';
  @override
  String get serverSaysPublic => 'The server says its public address is:';
  @override
  String get cancel => 'Cancel';
  @override
  String use(String address) => 'Use $address';

  @override
  String signInTo(String address) => 'Sign in to $address';
  @override
  String get signIn => 'Sign in';
  @override
  String get signInWithBrowser => 'Sign in with browser';
  @override
  String get signInOpensBrowser =>
      'It opens in a browser window, where your passkeys and saved '
      'sign-ins work.';
  @override
  String get useDifferentAddress => 'Use a different address';
  @override
  String get found => 'Found';
  @override
  String get signInUnfinished => "Sign-in didn't finish. Try again.";
  @override
  String get signInIncomplete =>
      "Sign-in didn't complete. Try again if you still want to sign in.";
  @override
  String get signInMismatch =>
      "That sign-in didn't match this account. Nothing was kept.";
  @override
  String signInNotStarted(String message) => message;
  @override
  String signInProblem(SignInProblem problem) => switch (problem) {
    SignInProblem.stateMismatch =>
      "That sign-in didn't match this one, so nothing was kept. Try again.",
    SignInProblem.issuerMismatch => 'That sign-in came from somewhere else, so nothing was kept. Try again, or use a different address.',
    SignInProblem.accessDenied =>
      "The server didn't let you in. Try again, or ask whoever runs it.",
    SignInProblem.authorizationFailed =>
      "The server couldn't start the sign-in. Try again.",
    SignInProblem.tokenRequestFailed =>
      "The server didn't finish the sign-in. Try again.",
    SignInProblem.invalidIdToken => "The server's answer couldn't be trusted, so nothing was kept. Try again, or use a different address.",
    SignInProblem.browserLaunchFailed ||
    SignInProblem.authenticationSessionFailed ||
    SignInProblem.authenticationSessionCancelled =>
      "Sign-in couldn't start. Return to Stube and try again.",
  };
  @override
  String adoptFailure(AdoptFailure failure) => switch (failure) {
    AdoptFailure.serverNotReady => "This server's sign-in setup isn't ready. Try again, or use a different address.",
    AdoptFailure.issuerMismatch => "This server's sign-in doesn't match its address, so nothing was kept. Use a different address.",
    AdoptFailure.noRefreshToken =>
      "The server wouldn't keep you signed in, so nothing was kept. Try again.",
    AdoptFailure.invalidAccount =>
      "The server didn't say who signed in, so nothing was kept. Try again.",
    AdoptFailure.accountLocked =>
      'Another task is signing in to this account. Try again in a moment.',
    AdoptFailure.storageUnavailable =>
      "Couldn't use this phone's storage to keep your sign-in. Try again.",
    AdoptFailure.accountNotSaved =>
      "Couldn't save your sign-in on this phone. Try again.",
    AdoptFailure.inconsistent =>
      "Your sign-in couldn't be kept cleanly. Try again to finish it.",
    AdoptFailure.abandoned => 'That sign-in ended before it could be kept.',
  };
  @override
  String get signOut => 'Sign out';
  @override
  String get licenses => 'Licences';
  @override
  String get licensesMeaning => 'Open source software and fonts';
  @override
  String get language => 'Language';
  @override
  String get deviceLanguage => 'Same as this device';
  @override
  String get deviceLanguageAdvice => 'Each device uses its own language.';
  @override
  String get currentLanguage => 'Current';
  @override
  String get languageNotSaved =>
      "Couldn't save the language. Check your connection and try again.";

  @override
  String get more => 'More';
  @override
  String get allApps => 'All apps';
  @override
  String countNew(int count) => '$count new';
  @override
  String moreThanNew(int count) => 'more than $count new';

  @override
  String get retry => 'Retry';
  @override
  String get back => 'Back';
  @override
  String get moreActions => 'More actions';
  @override
  String mediaLabel(StubeMediaItem item) => item.label;
  @override
  String retryThumbnail(String label) => 'Retry thumbnail, $label';
  @override
  String get newMark => 'New';
  @override
  String toastKind(StubeToastKind kind) => kind.spoken;
  @override
  String get photosPerRow => 'Photos per row';
  @override
  String get offlineSaved => 'Offline, showing saved items';
  @override
  String get notRefreshed => 'Couldn’t refresh. This may be out of date.';
  @override
  String retryIn(int seconds) => 'Retry in $seconds s';
  @override
  String traceId(String id) => 'Trace ID: $id';
  @override
  ({String title, String? detail}) problem(
    String type, {
    required String title,
    String? detail,
  }) => switch (type) {
    'urn:stube:problem:unauthenticated' => (
      title: 'Sign in again',
      detail: "The server didn't accept your sign-in.",
    ),
    _ => (title: title, detail: detail),
  };
}
