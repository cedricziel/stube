import '../files_link.dart';
import 'devices_texts.dart';
import 'hub_texts.dart';
import 'list_share_texts.dart';
import 'mac_texts.dart';
import 'members_texts.dart';
import 'tasks_texts.dart';
import 'transfers_texts.dart';

/// Hub in English.
class EnglishHubTexts extends HubTexts {
  /// Creates the texts.
  const EnglishHubTexts();

  @override
  MembersTexts get members => const EnglishMembersTexts();
  @override
  DevicesTexts get devices => const EnglishDevicesTexts();
  @override
  MacTexts get mac => const EnglishMacTexts();
  @override
  TransfersTexts get transfers => const EnglishTransfersTexts();
  @override
  String copyValue(String label) => 'Copy ${label.toLowerCase()}';
  @override
  String valueCopied(String label) => '$label copied';
  @override
  String valueNotCopied(String label) =>
      "Couldn't copy the ${label.toLowerCase()}.";
  @override
  TasksTexts get tasksTexts => const EnglishTasksTexts();
  @override
  ListShareTexts get listShare => const EnglishListShareTexts();
  @override
  String get welcome =>
      "Your family's files and apps, kept on your own server at home.";
  @override
  String get loading => 'Loading';
  @override
  String get tryAgain => 'Try again';
  @override
  String get notPrivate =>
      "Stube Hub can't keep your sign-in out of this device's backups, so it can't save it here. Nothing was stored.";
  @override
  String get notStarted =>
      "Stube Hub couldn't start. Nothing was changed. Try again.";
  @override
  String get accountsUnreadable =>
      "Stube Hub couldn't read the accounts saved on this phone right now. Nothing was changed. Try again.";
  @override
  String get accountUnavailable =>
      "An account on this phone can't be used right now. Nothing was removed. Try again.";
  @override
  String get signInAgain => 'Sign in again to continue.';
  @override
  String get signInAgainForApps =>
      'Sign in again to let Stube Hub read your apps.';
  @override
  String leftHousehold(String household) =>
      'You left $household. Sign in again to continue.';
  @override
  String get signedOutDataLeft =>
      "You're signed out, but some saved data couldn't be removed from this phone.";
  @override
  String get webDataLeft =>
      "Web sign-in data couldn't be removed from this phone yet. Stube Hub will try again.";
  @override
  String signOutOf(String address) => 'Sign out of $address?';
  @override
  String get signOutMeaning =>
      'Stube Hub forgets your sign-in on this phone. Your data stays on the server.';
  @override
  String unsavedNotes(int count) =>
      'Text in ${count == 1 ? '1 note' : '$count notes'} is only on this device. Signing out deletes it.';
  @override
  String unsavedElsewhere(int count) =>
      '${count == 1 ? '1 note is' : '$count notes are'} in another household. Switch there first to save the text.';
  @override
  String get saveFirst => 'Save first';
  @override
  String get signOutAndDelete => 'Sign out and delete';
  @override
  String get unsavedTextLeft =>
      "You're signed out, but the unsaved text of your notes couldn't be deleted from this device. Sign in and out again to delete it.";
  @override
  String get settingsOfYou => 'You';
  @override
  String get settingsOfHome => 'This home';
  @override
  String get settingsOfApp => 'Stube';
  @override
  String get signedInUnnamed => "You're signed in";
  @override
  String signedInAs(String name) => 'Signed in as $name';
  @override
  String get signingOut => 'Signing out…';
  @override
  String get signOutBusy =>
      "Signing out didn't happen because another task is using this account. You're still signed in. Try again.";
  @override
  String get signOutKeptSignIn =>
      "Couldn't remove your sign-in from this phone. Try signing out again.";
  @override
  String get signOutUnfinished =>
      "Signing out didn't finish. You may still be signed in. Try again.";
  @override
  String copyAddress(String? app) => 'Copy ${app ?? 'server'} address';
  @override
  String addressCopied({required bool app}) =>
      app ? 'App address copied' : 'Server address copied';
  @override
  String addressNotCopied({required bool app}) => app
      ? "Couldn't copy the app address."
      : "Couldn't copy the server address.";
  @override
  String shareAddress(String? app) => 'Share ${app ?? 'server'} address';
  @override
  String get shareNotOpened => "Couldn't open the share sheet. Try again.";
  @override
  String get household => 'Household';
  @override
  String get householdLoading => 'Loading…';
  @override
  String get householdUnknown => 'Unknown';
  @override
  String get chooseHousehold => 'Choose another household';
  @override
  String get switchHousehold => 'Switch household';
  @override
  String get filterHouseholds => 'Filter households';
  @override
  String get clearHouseholdFilter => 'Clear household filter';
  @override
  String get noMatchingHouseholds => 'No matching households';
  @override
  String get currentHousehold => 'Current';
  @override
  String get refreshHouseholds => 'Refresh households';
  @override
  String get householdsNotLoaded => "Couldn't load your households.";
  @override
  String get signInOnceMore => 'Sign in again';
  @override
  String get householdMembers => 'Household members';
  @override
  String get peopleAndRoles => 'People and roles';
  @override
  String noLongerMember(String household) =>
      'You are no longer a member of $household. It was taken off your list.';
  @override
  String householdNeedsSignIn(String household) =>
      '$household needs you to sign in again before you can open it.';
  @override
  String householdNotSwitched(String household) =>
      "Couldn't switch to $household.";
  @override
  String stillIn(String household) => "You're still in $household.";
  @override
  String get apps => 'Modules';
  @override
  String appsOn(int count) => '$count turned on';
  @override
  String get searchHousehold => 'Search household';
  @override
  String get files => 'Files';
  @override
  String get photos => 'Photos';
  @override
  String get music => 'Music';
  @override
  String get tasks => 'Tasks';
  @override
  String get calendar => 'Calendar';
  @override
  String get contacts => 'Contacts';
  @override
  String both(String first, String last) => '$first and $last';
  @override
  String get sessions => 'Sessions and devices';
  @override
  String get sessionsMeaning => 'Review sign-ins or sign out another device';
  @override
  String get offlineFolder => 'Offline folder';
  @override
  String get offlineFolderMeaning => 'Keep a private copy on this Mac';
  @override
  String get checkedCopy => 'Checked folder copy';
  @override
  String get checkedCopyMeaning => 'Save and verify a new copy from Home';
  @override
  String get openLink => 'Open a link';
  @override
  String openLinkMeaning({required bool files}) =>
      files ? 'An app address, Files folder or file' : 'An app address';
  @override
  String get backups => 'Backups';
  @override
  String get backupStatusFailed => "Couldn't load the backup status.";
  @override
  String get backupStatusAgain => 'Retry server status';
  @override
  String get noBackup => 'No backup recorded yet';
  @override
  String get noBackupAdvice =>
      'Check that scheduled backups are enabled and separate storage is connected.';
  @override
  String get noGoodBackup => 'No successful backup recorded.';
  @override
  String lastGoodBackup(String when) => 'Last good backup: $when';
  @override
  String lastUpdateCopied(String when) =>
      'Last update: $when, with a copy of the database made first.';
  @override
  String lastUpdateNoDestination(String when) =>
      'The last update ($when) ran without a copy of the database, because no backup destination is set up.';
  @override
  String lastUpdateNoStep(String when) =>
      'The last update ($when) ran without the copy step, so no copy of the database was made first. The backup guide describes how to get one.';
  @override
  String lastUpdateWithoutCopy(String when, String? reason) =>
      'Warning: the last update ($when) ran without a copy of the database, because it could not be made: ${reason ?? 'no reason recorded'}.';
  @override
  String get backupsStopped =>
      'Backups have stopped. Check the schedule and reconnect the original storage.';
  @override
  String get backupFull =>
      'The backup destination is full. Free space there or choose another destination.';
  @override
  String get backupFailed =>
      'The last attempt failed. Check the backup service log and reconnect the original storage before the next retry.';
  @override
  String get checkAgain => 'Check again';
  @override
  String get howToRecover => 'How to recover';
  @override
  String get hideRecovery => 'Hide recovery steps';
  @override
  String get recoverySteps =>
      'A recorded success cannot confirm the copy still exists. Keep the old host offline. Have the operator run deep verification on a trusted copy on an empty replacement before restoring with the separately saved key. If either step fails, keep the replacement offline.\n\nLater changes will be lost. Reconnect external media separately. Review members, shares and sign-in methods. Revoke restored sessions and app passwords that should no longer work before reopening access.';

  @override
  String get home => 'Home';
  @override
  String get settings => 'Settings';
  @override
  String get accountAndSettings => 'Account and settings';
  @override
  String get search => 'Search';
  @override
  String get tasksInProgress => 'Tasks in progress';
  @override
  String returnTo(String app) => 'Return to $app';
  @override
  String turnedOff(String app) => '$app was turned off';
  @override
  String switchedTo(String household) => 'Switched to $household';
  @override
  String switchedWithDataLeft(String household) =>
      'Switched to $household. Web sign-in data from the previous household '
      "couldn't be removed yet; Stube Hub will try again.";
  @override
  String switchingTo(String household) => 'Switching to $household…';
  @override
  String notifications(int unread) =>
      unread < 1 ? 'Notifications' : 'Notifications, $unread unread';
  @override
  String notificationsOver(int count) =>
      'Notifications, more than $count unread';
  @override
  String greeting(int hour, String name) => _named(switch (hour) {
    < 12 => 'Good morning',
    < 18 => 'Good afternoon',
    _ => 'Good evening',
  }, name);
  @override
  String get noApps => 'No apps are turned on for this household.';
  @override
  String get today => 'Today';
  @override
  String todayLine(int events, int tasks, {required bool overdue}) {
    final parts = [
      if (events > 0) '${upToNine(events)} ${events == 1 ? 'event' : 'events'}',
      if (tasks > 0)
        '${upToNine(tasks)} ${tasks == 1 ? 'task' : 'tasks'} '
            '${overdue ? 'overdue' : 'due'}',
    ];
    return 'Today: ${parts.join(', ')}';
  }

  @override
  String todayMore(int count, String app) => '$count more in $app';
  @override
  String get allDay => 'All day';
  @override
  String until(String time) => 'Until $time';
  @override
  String get birthday => 'Birthday';
  @override
  String get untitledEvent => 'Untitled event';
  @override
  String get overdue => 'Overdue';
  @override
  String get dueToday => 'Due today';
  @override
  String get assignedToNobody => 'assigned to nobody';
  @override
  String get recentFiles => 'Pick up where you left off';
  @override
  String get ownFiles => 'Home';
  @override
  String filesOf(String? owner) =>
      owner == null ? 'Shared files' : "$owner's files";
  @override
  String changed(String age) => 'Changed · $age';
  @override
  String ago(Duration gap) => switch (gap) {
    Duration(inMinutes: < 1) => 'just now',
    Duration(inHours: < 1, :final inMinutes) => '$inMinutes min ago',
    Duration(inDays: < 1, :final inHours) => '$inHours h ago',
    Duration(:final inDays) => '$inDays ${inDays == 1 ? 'day' : 'days'} ago',
  };
  @override
  String dateIn(String date, int year) => '$date, $year';
  @override
  String newPhotos(String? person) =>
      person == null ? 'New photos' : 'New photos from $person';
  @override
  String newIn(int count, String album) => '$count new in $album';
  @override
  String get openAlbum => 'Open album';

  @override
  String get runsNative => 'Native';
  @override
  String get runsWeb => 'Web';
  @override
  String get runsInBrowser => 'Browser';
  @override
  String appDetails(String mode, String version) => '$mode · Version $version';
  @override
  String get appList => 'Modules';
  @override
  String get refreshApps => 'Refresh apps';
  @override
  String get refreshingApps => 'Refreshing apps';
  @override
  String get noAppsOn => 'No modules are turned on';
  @override
  String get noAppsOnMeaning => 'Modules your household turns on appear here.';
  @override
  String get filterApps => 'Filter modules';
  @override
  String get clearAppFilter => 'Clear module filter';
  @override
  String get noMatchingApps => 'No matching modules';
  @override
  String get offForHousehold => 'Off for this household';
  @override
  String get turnOn => 'Turn on';
  @override
  String turnOnApp(String app) => 'Turn on $app';
  @override
  String turnOnDenied(String app) =>
      "You can't turn $app on. Ask a household owner or admin.";
  @override
  String turnOnWaits(String app) =>
      "$app's data is still being deleted. Turn it on when that has finished.";
  @override
  String turnOnFailed(String app) => "$app couldn't be turned on. Try again.";
  @override
  String get openInHub => 'Open in Hub';
  @override
  String openAppInHub(String app) => 'Open $app in Hub';
  @override
  String get openInBrowser => 'Open in browser';
  @override
  String openAppInBrowser(String app) => 'Open $app in browser';
  @override
  String notOpenedInBrowser(String app) =>
      "$app couldn't be opened in the browser.";
  @override
  String tryAgainWith(String app) => 'Try again with $app';
  @override
  String get opensInBrowser => 'Opens in your browser.';
  @override
  String get itOpensInBrowser => 'It opens in your browser.';
  @override
  String get browserIsSeparate =>
      'Your browser signs in on its own and may be in a different household than Hub. Check the household there before you add or change anything.';
  @override
  String get copyShortcut => 'Copy shortcut link';
  @override
  String copyShortcutFor(String app) => 'Copy shortcut link for $app';
  @override
  String get shortcutCopied => 'Shortcut link copied';
  @override
  String get shortcutNotCopied => "Couldn't copy the shortcut link.";
  @override
  String openingApp(String app) => 'Opening $app…';
  @override
  String appNotOpened(String app) => "$app wasn't opened";
  @override
  String appCannotOpen(String app) => "$app couldn't be opened";
  @override
  String get webSignInDiffers =>
      'The web sign-in on this phone belongs to another account or household than Hub, so nothing was loaded.';
  @override
  String get answerDiffers =>
      'The server answered for another account or household than the one Hub is signed in to, so nothing was loaded.';
  @override
  String get checkConnection => 'Check your connection and try again.';
  @override
  String appSignInEnded(String app) => 'Your sign-in for $app ended.';
  @override
  String appAddedLater(String app) =>
      'You signed in before $app was added. Sign in again to use it.';
  @override
  String noAccess(String app) => 'No access to $app';
  @override
  String noAccessMeaning(String app) =>
      "You don't have access to $app in this household. Ask a household admin.";
  @override
  String appNotInHub(String app) =>
      "$app isn't available in the app on this server.";
  @override
  String appNotOffered(String app) =>
      "This server doesn't offer $app to this household.";
  @override
  String appNeedsUpdate(String app) => '$app needs a newer app.';
  @override
  String appClosed(String app) => '$app closed';
  @override
  String get webSessionEnded => 'Its web session ended.';
  @override
  String get oldWebDataLeft =>
      "Web sign-in data from before couldn't be removed from this phone yet, so nothing was loaded.";
  @override
  String get lastPageOpen =>
      "The page from before hasn't closed yet, so nothing was loaded.";
  @override
  String get noWebView => "Hub couldn't start the web view.";

  @override
  String get notificationSettings => 'Notification settings';
  @override
  String get chooseNotifications => 'Notification settings';
  @override
  String get loadingNotifications => 'Loading notifications';
  @override
  String get notificationsNotLoaded => "Couldn't load notifications";
  @override
  String get moreNotificationsNotLoaded => "Couldn't load more notifications.";
  @override
  String get notificationsNotRefreshed =>
      "Couldn't refresh. This list may be out of date.";
  @override
  String get markAllRead => 'Mark all read';
  @override
  String get notMarkedRead => "Couldn't mark them read.";
  @override
  String get noNotifications => 'No notifications';
  @override
  String get showMore => 'Show more';
  @override
  String fromPerson(String name) => 'From $name';
  @override
  String get fromFormerMember => 'From someone who left';
  @override
  String get unread => 'Unread';
  @override
  String dismiss(String notice) => 'Dismiss $notice';
  @override
  String get notDismissed => "Couldn't dismiss the notification.";
  @override
  String get noLongerAvailable => 'This is no longer available.';
  @override
  String get notOpened => "Couldn't open that. Try again.";
  @override
  String get loadingNotificationSettings => 'Loading notification settings';
  @override
  String get notificationSettingsNotLoaded =>
      "Couldn't load notification settings";
  @override
  String get settingNotChanged => "Couldn't change that setting.";
  @override
  String get nothingToSwitch => 'Nothing to switch yet';
  @override
  String get notifyAbout => 'Notify me about';
  @override
  String get searchWords => 'Search words';
  @override
  String get startSearch => 'Search';
  @override
  String get notSearched => "Couldn't search this household";
  @override
  String get resultNotOpened => "Couldn't open this item.";
  @override
  String get someResultsElsewhere => "Some results can't be opened in Hub.";
  @override
  String get nextResults => 'Next results';
  @override
  String get noMatches => 'No matches';
  @override
  String get privatePlace => 'Private';
  @override
  String get untitled => 'Untitled';
  @override
  String get note => 'Note';
  @override
  String get taskList => 'List';
  @override
  String get album => 'Album';
  @override
  String get person => 'Person';
  @override
  String get track => 'Track';
  @override
  String get artist => 'Artist';
  @override
  String get appsNotLoaded => "Couldn't load your apps";
  @override
  String get appsNotRefreshed => "Couldn't refresh your apps.";
  @override
  String get openOfflineFolder => 'Open offline folder';
  @override
  String get endedFolder => 'The previous folder no longer syncs';
  @override
  String endedFolderValue(String name) =>
      'Syncing was stopped on this Mac or from another device. '
      'Previous folder: Hub Documents / $name. '
      'Changes there stay on this Mac. '
      'To sync again, create a new private copy.';

  @override
  String get sharedTooLong =>
      'The shared text is too long. Paste just the Files link.';
  @override
  String get link => 'Link';
  @override
  String get clearLink => 'Clear link';
  @override
  String get useLinkOnly => 'Use link only';
  @override
  String get opening => 'Opening…';
  @override
  String get reviewShortcut => 'Review shortcut';
  @override
  String get open => 'Open';
  @override
  String fileOrFolder({required bool folder}) =>
      folder ? 'Files folder' : 'Files file';
  @override
  String get linkNotOpened => "Couldn't open that link. Try again.";
  @override
  String get linkNotInBrowser => "Couldn't open that link in the browser.";
  @override
  String get linkNotForHub =>
      "That link isn't one Hub can open. Open it again from where you got it.";
  @override
  String get linkInOtherHousehold =>
      'Open the link again in the current household.';
  @override
  String get appHasNoTab =>
      'That app has no tab in Hub. Check Settings → Modules.';
  @override
  String get noMusicHere => 'Music is unavailable in this household.';
  @override
  String get pasteAppAddress =>
      'Paste an app address from Settings → Modules on this server.';
  @override
  String get noFilesHere =>
      "Hub can't open that link. Files isn't available here.";
  @override
  String linkIntro({
    required String host,
    required bool shared,
    required bool files,
    required bool photos,
    required bool music,
  }) {
    final supported = switch ((files, photos)) {
      (true, true) => 'an address from Modules, a Files link or a Photos link',
      (true, false) => 'an address from Modules or a Files link',
      (false, true) => 'an address from Modules or a Photos link',
      (false, false) => 'an address from Modules',
    };
    final accepted = music ? '$supported or a Music track link' : supported;
    return shared
        ? 'Another app shared this. Check it is $accepted on $host, then open it.'
        : 'Paste $accepted on $host.';
  }

  @override
  String linkRefused(
    FilesLinkRefusal refusal, {
    required String host,
    String? household,
    bool pasted = true,
  }) => switch (refusal) {
    FilesLinkRefusal.empty =>
      pasted
          ? 'Paste an app address or Files link first.'
          : "That link doesn't hold a web address Hub can open.",
    FilesLinkRefusal.notALink =>
      pasted
          ? "That isn't a web link. Paste one whole link."
          : "That link doesn't hold a web address Hub can open.",
    FilesLinkRefusal.unsafe =>
      "This link can't be opened: it carries a sign-in or isn't served the way "
          '$host is. Copy it again from Files.',
    FilesLinkRefusal.otherServer =>
      'That link is for another server. Hub opens links to $host only.',
    FilesLinkRefusal.notFiles =>
      'Hub can’t open that link. Use a Files folder or file link.',
    FilesLinkRefusal.notCanonical =>
      "That isn't a Files folder or file link Hub can open. Copy it again from "
          'the address bar in Files.',
    FilesLinkRefusal.filesOff =>
      "Files isn't turned on for ${household ?? 'this household'}.",
    FilesLinkRefusal.filesUnsupported =>
      "Files on this server can't open this link in Hub yet.",
    FilesLinkRefusal.denied =>
      "You don't have access to Files in ${household ?? 'this household'}. Ask a household admin.",
    FilesLinkRefusal.notFound =>
      "That folder or file isn't available in ${household ?? 'this household'}. It may have been "
          'removed, not shared with you, or be in another household.',
    FilesLinkRefusal.unavailable =>
      "Couldn't check that link. Check your connection and try again.",
    FilesLinkRefusal.signInAgain => 'Your sign-in ended. Sign in again.',
  };
}

String _named(String greeting, String name) =>
    name.isEmpty ? greeting : '$greeting, $name';
