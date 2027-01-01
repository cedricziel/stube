import 'package:stube_core/stube_core.dart' show StepUpProblem;

import '../files_place.dart' show FilesPlaceFailure, FilesPlaceStatus;
import '../watch_direct.dart' show WatchDirectFailure, WatchDirectStatus;
import 'members_texts.dart';

/// The device whose steps are shown.
enum PhoneSystem {
  /// An iPhone or iPad.
  iphone('iPhone'),

  /// An Android phone.
  android('Android'),

  /// A Mac.
  mac('Mac');

  const PhoneSystem(this.label);

  /// How it is called in every language.
  final String label;
}

/// The words of the pages that connect a phone, set up this device and list the sign-ins. The web
/// settings say the same (`web/system/src/texts`), so change both. `app` is an app's name,
/// `account` is `CalDAV` or `CardDAV`.
abstract class DevicesTexts {
  /// For the languages.
  const DevicesTexts();

  /// An app named by its [id] alone.
  String app(String id);

  /// While something loads.
  String get loading;

  /// Tries again.
  String get tryAgain;

  /// Leaves a question unanswered.
  String get cancel;

  /// Leaves the new password.
  String get done;

  /// Why a fresh sign-in did not count.
  String stepUp(StepUpProblem problem);

  /// While the person signs in again.
  String get waitingForSignIn;

  /// The page that connects a phone.
  String connectTitle(String app);

  /// Names the app in the page where the title doesn't.
  String? connectIntro(String app);

  /// Its values could not be read.
  String get phoneNotLoaded;

  /// Nobody answered the creation.
  String get noAnswer;

  /// Nobody confirmed the disconnection.
  String get notConfirmed;

  /// The phone called [name] was disconnected.
  String disconnected(String name);

  /// A phone that never signed in.
  String get neverUsed;

  /// When a phone or sign-in was used last.
  String lastUsed(String when);

  /// The phone reaches the address.
  String get reachable;

  /// The address works on the server alone, or is not [secure].
  String unreachable({required bool secure});

  /// The steps on [system]. The lists of Tasks go to the app for [reminders], everything else to
  /// the app of the same name.
  List<String> steps(
    PhoneSystem system,
    String app,
    String account, {
    bool reminders = false,
  });

  /// Android needs an app for [account].
  String androidNeeds(String account);

  /// What else a phone opens.
  String alsoOpens(String apps);

  /// Disconnects a phone, for a screen reader with its [name].
  String disconnect([String? name]);

  /// Asks before that; [apps] are the others it opens, or empty.
  String disconnectQuestion(String name, String apps);

  /// While it is disconnected.
  String get disconnecting;

  /// Agrees to it.
  String get disconnectPhone;

  /// What "Set up this device" does.
  String get setUpAdvice;

  /// The setup went on in the browser.
  String get setUpContinues;

  /// The heading of the way without that.
  String get byHand;

  /// What to do with the values.
  String get byHandAdvice;

  /// The password is shown once.
  String get passwordOnce;

  /// The address.
  String get server;

  /// The username.
  String get username;

  /// The password.
  String get password;

  /// The heading of the phones.
  String get phones;

  /// None yet.
  String get noPhones;

  /// A password for [name] may exist although nobody saw it.
  String unconfirmed(String name);

  /// The button to the form.
  String get createPassword;

  /// While it is created.
  String get creatingPassword;

  /// The server takes long.
  String get slow;

  /// Leaves it.
  String get stopWaiting;

  /// The phone's name.
  String get phoneName;

  /// Creates it.
  String get create;

  /// The page that sets up this device, and the button to it.
  String get setUpTitle;

  /// Its apps could not be read.
  String get setUpNotLoaded;

  /// The browser stayed closed.
  String get browserNotOpened;

  /// The setup did not start.
  String get setUpNotStarted;

  /// How it goes on in the browser, on [android] or an Apple device.
  String setUpHow({required bool android});

  /// Accounts made by hand must go first.
  String get removeOld;

  /// The device's name.
  String get deviceName;

  /// The connection [name] is replaced.
  String replaces(String name);

  /// The connection [name] stays.
  String keeps(String name);

  /// An app that is not chosen leaves an Apple device, because a new file replaces the old one.
  String get leftOut;

  /// While the setup opens.
  String get openingSetUp;

  /// Goes on, and [replaces] a connection.
  String goOn({required bool replaces});

  /// Shows Stube in the system's Files app, or in [finder] on a Mac.
  String filesPlace({required bool finder});

  /// How that stands, in a word.
  String filesPlaceState(FilesPlaceStatus status);

  /// What it gives, or what became of it.
  String filesPlaceMeaning(FilesPlaceStatus status, {required bool finder});

  /// Where changes went that the server did not have when the place was removed.
  String filesPlaceKept(List<String> folders);

  /// That there are such changes, in a word or two.
  String get filesPlaceKeptState;

  /// Opens their folder in Finder.
  String get showFolder;

  /// What ends it.
  String get filesPlaceEnds;

  /// Why it did not work.
  String filesPlaceFailed(FilesPlaceFailure failure, {required bool finder});

  /// Lets the Watch read shared lists without the iPhone.
  String get watchDirect;

  /// How that stands, in a word or two.
  String watchDirectState(WatchDirectStatus status);

  /// What it gives, or what it takes to turn it on.
  String watchDirectMeaning(WatchDirectStatus status);

  /// What the Watch may do, and what ends it.
  String get watchDirectEnds;

  /// Why it did not work.
  String watchDirectFailed(WatchDirectFailure failure);

  /// Adds it.
  String get turnOn;

  /// Removes it.
  String get turnOff;

  /// Gives it a new sign-in.
  String get signInAgain;

  /// While it is added or removed.
  String get connecting;

  /// The page of the sign-ins.
  String get sessions;

  /// While they are read.
  String get checkingSessions;

  /// The server refused.
  String get sessionsDenied;

  /// They could not be read.
  String get sessionsNotLoaded;

  /// There are none.
  String get noSessions;

  /// Marks this device's own.
  String get thisDevice;

  /// When it signed in.
  String signedIn(String when);

  /// Signs a device out.
  String get signOut;

  /// The same with the [client] and [when] it signed in.
  String signOutOf(String client, String when);

  /// Asks before a device is signed out.
  String signOutQuestion(String client, String when);

  /// A day and a time on it.
  String moment(String date, String time);

  /// Agrees to it, for a screen reader with what [signOutOf] says.
  String confirmSignOut([String? what]);

  /// Reads them again.
  String get reload;
}

/// English.
class EnglishDevicesTexts extends DevicesTexts {
  /// Creates the texts.
  const EnglishDevicesTexts();

  @override
  String app(String id) =>
      '${id.substring(0, 1).toUpperCase()}${id.substring(1)}';
  @override
  String get loading => 'Loading';
  @override
  String get tryAgain => 'Try again';
  @override
  String get cancel => 'Cancel';
  @override
  String get done => 'Done';
  @override
  String stepUp(StepUpProblem problem) =>
      const EnglishMembersTexts().stepUp(problem);
  @override
  String get waitingForSignIn => 'Waiting for your sign-in';
  @override
  String connectTitle(String app) => 'Connect a phone to $app';
  @override
  String? connectIntro(String app) => null;
  @override
  String get phoneNotLoaded => 'Could not load what your phone needs.';
  @override
  String get noAnswer => 'There was no answer. Try again.';
  @override
  String get notConfirmed => 'The server did not confirm this. Try again.';
  @override
  String disconnected(String name) => '$name can no longer sign in.';
  @override
  String get neverUsed => 'Never used';
  @override
  String lastUsed(String when) => 'Last used $when';
  @override
  String get reachable =>
      'The phone must be able to reach this address, also away from home.';
  @override
  String unreachable({required bool secure}) =>
      'A phone cannot use this address, because ${secure ? 'it only works on the server itself' : 'it does not start with https'}. '
      'The person who runs this server can change it.';

  @override
  List<String> steps(
    PhoneSystem system,
    String app,
    String account, {
    bool reminders = false,
  }) {
    if (reminders) return _reminders(system);
    final contacts = account == 'CardDAV';
    // A phone saves a new contact where it likes. Only a look in Stube shows where.
    const check =
        'Save a test contact on the device, then look in Stube whether it is '
        'in Private or in Household.';
    final apple = [
      'In $app, use Private for your own ${contacts ? 'contacts' : 'events'} '
          'and Household for shared ones. Decline any offer to merge or upload.',
      if (contacts)
        '$check To change it, choose another Default Account in the settings of $app.',
    ];
    return switch (system) {
      PhoneSystem.android => [
        'Install an app that syncs $account from your app store.',
        'In that app, add an account with the server address, username and app password.',
        'Select Private and Household and let the app sync. They then appear in your phone’s ${app.toLowerCase()} app.',
        if (contacts) check,
      ],
      PhoneSystem.mac => [
        'Open System Settings on the Mac, then Internet Accounts.',
        'Click Add Account, then Add Other Account, then $account account.',
        'Enter the username, app password and server address. If the Mac asks for an account type, choose Manual.',
        ...apple,
      ],
      // Apple names these steps differently in its two apps.
      PhoneSystem.iphone => [
        'Open the iPhone’s Settings, then Apps, $app and ${contacts ? 'Contact Accounts' : 'Calendar Accounts'}.',
        'Tap Add Account, then ${contacts ? 'Other' : 'Add Other Account'}, then Add $account Account.',
        'Enter the server address, username and app password, then save.',
        ...apple,
      ],
    };
  }

  List<String> _reminders(PhoneSystem system) => switch (system) {
    PhoneSystem.iphone => const [
      'Open the iPhone’s Settings, then Apps, Reminders and Reminders Accounts.',
      'Tap Add Account, then Other, then Add CalDAV Account.',
      'Enter the server address, username and app password. Turn on Reminders, then save.',
      'Your lists appear in Reminders with the names they have in Stube. Decline any offer to merge or upload.',
    ],
    PhoneSystem.mac => const [
      'Open System Settings on the Mac, then Internet Accounts.',
      'Click Add Account, then Add Other Account, then CalDAV account.',
      'Enter the username, app password and server address. If the Mac asks for an account type, choose Manual.',
      'Turn on Reminders. Your lists appear there with the names they have in Stube. Decline any offer to merge or upload.',
    ],
    PhoneSystem.android => const [
      'Install the apps DAVx5 and Tasks.org. DAVx5 syncs your lists, and Tasks.org shows them.',
      'In DAVx5, add an account with the server address, username and app password.',
      'Select your lists and let DAVx5 sync. They then appear in Tasks.org.',
    ],
  };

  @override
  String androidNeeds(String account) =>
      'Android has no $account account of its own, so it needs an extra app.';
  @override
  String alsoOpens(String apps) => 'Also opens $apps';
  @override
  String disconnect([String? name]) =>
      name == null ? 'Disconnect' : 'Disconnect $name';
  @override
  String disconnectQuestion(String name, String apps) =>
      'Disconnect $name? It stops syncing. What it already downloaded can stay on it.'
      '${apps.isEmpty ? '' : ' It also stops opening $apps.'}';
  @override
  String get disconnecting => 'Disconnecting';
  @override
  String get disconnectPhone => 'Disconnect phone';
  @override
  String get setUpAdvice =>
      'Set up this device connects the apps that are already on it, such as its calendar. You choose what they show, and type no address and no password. Photos and Files have their own Stube apps.';
  @override
  String get setUpContinues =>
      'The setup continues in your browser. Follow the steps there.';
  @override
  String get byHand => 'Connect by hand';
  @override
  String get byHandAdvice =>
      'Create an app password for the phone. Then enter it there with these values.';
  @override
  String get passwordOnce =>
      'The app password is shown only now. Enter it on the phone with the other values.';
  @override
  String get server => 'Server address';
  @override
  String get username => 'Username';
  @override
  String get password => 'App password';
  @override
  String get phones => 'Connected phones';
  @override
  String get noPhones => 'No phone connected yet.';
  @override
  String unconfirmed(String name) =>
      'The server did not confirm the app password for $name. An unused one may exist. If it is in this list, choose Disconnect and create a new one.';
  @override
  String get createPassword => 'Create app password';
  @override
  String get creatingPassword => 'Creating app password';
  @override
  String get slow =>
      'There is no answer yet. You can wait or stop. If you stop, an unused app password may exist. You can disconnect it here.';
  @override
  String get stopWaiting => 'Stop waiting';
  @override
  String get phoneName => 'Phone name';
  @override
  String get create => 'Create';
  @override
  String get setUpTitle => 'Set up this device';
  @override
  String get setUpNotLoaded => 'Could not load what this device can use.';
  @override
  String get browserNotOpened => 'Could not open the browser. Try again.';
  @override
  String get setUpNotStarted => 'The setup could not start. Try again.';
  @override
  String setUpHow({required bool android}) => android
      ? 'Android needs an extra app for this. Install the app DAVx5 first. The setup continues in your browser, and the page there opens DAVx5 with everything filled in.'
      : 'The setup continues in your default browser, which must be Safari. The page there gives you a file for this device and shows how to install it.';
  @override
  String get removeOld =>
      'If you added one of these apps to this device by hand before, remove that account from it first. Otherwise you see everything twice.';
  @override
  String get deviceName => 'Device name';
  @override
  String replaces(String name) =>
      '$name is already connected. This setup replaces that connection once the device uses it. For another device, enter another name.';
  @override
  String keeps(String name) =>
      'A connection called $name opens an app that you did not choose here, so it stays. You can disconnect it in the list of connected phones.';
  @override
  String get leftOut =>
      'An app that you leave out is removed from this device if a setup added it before.';
  @override
  String get openingSetUp => 'Opening the setup';
  @override
  String goOn({required bool replaces}) =>
      replaces ? 'Replace and continue' : 'Continue';
  @override
  String filesPlace({required bool finder}) =>
      finder ? 'Show in Finder' : 'Show in Files';
  @override
  String filesPlaceState(FilesPlaceStatus status) => switch (status) {
    FilesPlaceStatus.on => 'On',
    FilesPlaceStatus.disabled => 'Turned off by your Mac',
    FilesPlaceStatus.ended => 'Signed out',
    FilesPlaceStatus.busy => connecting,
    FilesPlaceStatus.off || FilesPlaceStatus.unknown => 'Off',
  };
  @override
  String filesPlaceMeaning(
    FilesPlaceStatus status, {
    required bool finder,
  }) => switch (status) {
    FilesPlaceStatus.on =>
      'Stube is in ${_place(finder)}. Other apps find your files there too, for example to attach one to a mail.',
    FilesPlaceStatus.disabled => 'Stube is turned off in the settings of your Mac. Open System Settings, search for “Extensions” and turn on Stube Hub there.',
    FilesPlaceStatus.ended =>
      'The sign-in for ${_place(finder)} ended, so it no longer shows your files.',
    _ when finder => 'See your files and shared folders in Finder, and open or attach them in other apps without opening Hub.',
    _ => "See your files and shared folders in this device's Files app, and attach them to a mail or a message without opening Hub.",
  };
  @override
  String filesPlaceKept(List<String> folders) =>
      'Some changes may not have reached your server. Your Mac kept them in ${folders.map((f) => '“$f”').join(', ')}. Copy what you need back into Stube.';
  @override
  String get filesPlaceKeptState => 'Check your changes';
  @override
  String get showFolder => 'Show folder';
  static String _place(bool finder) => finder ? 'Finder' : 'the Files app';
  @override
  String get filesPlaceEnds =>
      'Signing out of Hub or switching the household turns it off.';
  @override
  String filesPlaceFailed(FilesPlaceFailure failure, {required bool finder}) =>
      switch (failure) {
        FilesPlaceFailure.outdated =>
          'Your server needs an update before it can do this.',
        FilesPlaceFailure.server =>
          'The server did not allow it or did not answer. Try again.',
        FilesPlaceFailure.device =>
          'Could not change this in ${_place(finder)}. Try again.',
      };
  @override
  String get watchDirect => 'Use the Watch without iPhone';
  @override
  String watchDirectState(WatchDirectStatus status) => switch (status) {
    WatchDirectStatus.on => 'Connected',
    WatchDirectStatus.connecting => connecting,
    _ => 'Off',
  };
  @override
  String watchDirectMeaning(WatchDirectStatus status) => switch (status) {
    WatchDirectStatus.on || WatchDirectStatus.ending => 'Your Watch is connected to your server. You can use shared lists and your due tasks there even when your iPhone is switched off. For Today, keep the iPhone nearby.',
    _ => 'Use shared lists and your due tasks on your Apple Watch while your iPhone is at home or switched off. To turn this on, open Hub on the Watch and keep it near your iPhone.',
  };
  @override
  String get watchDirectEnds =>
      'The Watch gets a sign-in of its own, only for tasks and calendars. Signing out of Hub or switching the household ends it. You can also end “Stube on Apple Watch” under $sessions.';
  @override
  String watchDirectFailed(WatchDirectFailure failure) => switch (failure) {
    WatchDirectFailure.outdated => 'Your server needs an update before it can do this. Until then, the Watch keeps using your iPhone.',
    WatchDirectFailure.watch => 'Your iPhone cannot reach the Watch. Open Hub on the Watch, keep it nearby and try again.',
    WatchDirectFailure.address => 'The Watch cannot reach your server at its public address. Check that the address works outside your home and starts with https, then try again.',
    WatchDirectFailure.later =>
      'Your iPhone cannot reach the Watch. The Watch turns this off the next time Hub is open there with your iPhone nearby. To end its access now, end “Stube on Apple Watch” under $sessions.',
    WatchDirectFailure.refused =>
      'Your server or the Watch did not allow it. Try again.',
  };
  @override
  String get turnOn => 'Turn on';
  @override
  String get turnOff => 'Turn off';
  @override
  String get signInAgain => 'Sign in again';
  @override
  String get connecting => 'Connecting';
  @override
  String get sessions => 'Sessions and devices';
  @override
  String get checkingSessions => 'Checking sessions';
  @override
  String get sessionsDenied => 'Access denied. Check your account and reload.';
  @override
  String get sessionsNotLoaded =>
      'Could not verify your sessions. Reload to check which are still signed in.';
  @override
  String get noSessions => 'No active sessions found.';
  @override
  String get thisDevice => 'This device';
  @override
  String signedIn(String when) => 'Signed in $when';
  @override
  String get signOut => 'Sign out';
  @override
  String signOutOf(String client, String when) =>
      'Sign out $client signed in $when';
  @override
  String signOutQuestion(String client, String when) =>
      'Sign out $client signed in $when?';
  @override
  String moment(String date, String time) => '$date $time';
  @override
  String confirmSignOut([String? what]) =>
      what == null ? 'Confirm sign out' : 'Confirm: $what';
  @override
  String get reload => 'Reload';
}
