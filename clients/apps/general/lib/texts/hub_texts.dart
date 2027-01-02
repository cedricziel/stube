import 'package:flutter/widgets.dart';
import 'package:stube_ui/stube_ui.dart';

import '../files_link.dart';
import 'de.dart';
import 'devices_texts.dart';
import 'en.dart';
import 'list_share_texts.dart';
import 'mac_texts.dart';
import 'members_texts.dart';
import 'tasks_texts.dart';
import 'transfers_texts.dart';

/// What Hub says itself; the shared screens have their own in `StubeTexts` (interface-language
/// design D5). So far the pages before signing in and the account page are translated.
abstract class HubTexts {
  /// For the languages.
  const HubTexts();

  /// The texts in the language around [context].
  static HubTexts of(BuildContext context) =>
      _in(StubeLanguageScope.of(context));

  /// The texts for a part that translated and other screens share: in the language of the screen
  /// around [context].
  static HubTexts ofScreen(BuildContext context) =>
      _in(StubeTranslated.languageOf(context));

  /// The texts for a page that is shown while nobody is signed in: in the phone's language,
  /// also when a signed-in screen around [context] words them.
  static HubTexts signedOutOf(BuildContext context) =>
      _in(StubeLanguageScope.deviceOf(context));

  static HubTexts _in(StubeLanguage language) => switch (language) {
    StubeLanguage.english => const EnglishHubTexts(),
    StubeLanguage.german => const GermanHubTexts(),
    StubeLanguage.germanFormal => const FormalGermanHubTexts(),
  };

  /// The words of the page "Household members".
  MembersTexts get members;

  /// The words of the pages about phones, this device and sign-ins.
  DevicesTexts get devices;

  /// The words of Hub on the Mac.
  MacTexts get mac;

  /// The words for files that go in or out by hand.
  TransfersTexts get transfers;

  /// The button that copies the value called [label].
  String copyValue(String label);

  /// The value was copied.
  String valueCopied(String label);

  /// It was not.
  String valueNotCopied(String label);

  /// The words of the tasks.
  TasksTexts get tasksTexts;

  /// The words for sharing a task list.
  ListShareTexts get listShare;

  /// What the app is for, on the first page.
  String get welcome;

  /// Said by a spinner.
  String get loading;

  /// The button that does something again.
  String get tryAgain;

  /// The app's folder would end up in a backup of the device.
  String get notPrivate;

  /// Something unexpected stopped the start.
  String get notStarted;

  /// The saved accounts could not be read.
  String get accountsUnreadable;

  /// A saved account is there but cannot be opened.
  String get accountUnavailable;

  /// The sign-in ended.
  String get signInAgain;

  /// The sign-in does not cover the household's apps.
  String get signInAgainForApps;

  /// The person left [household], which ended the sign-in.
  String leftHousehold(String household);

  /// Signed out, but files of the account are still there.
  String get signedOutDataLeft;

  /// Signed out, but the web pages' cookies are still there.
  String get webDataLeft;

  /// Asks before signing out of the server at [address].
  String signOutOf(String address);

  /// What signing out does.
  String get signOutMeaning;

  /// Before signing out: [count] notes have text that is nowhere else, which signing out deletes.
  String unsavedNotes(int count);

  /// [count] of those notes are in another household, where only a switch lets the person save.
  String unsavedElsewhere(int count);

  /// Opens Notes in place of signing out.
  String get saveFirst;

  /// Signs out and deletes that text.
  String get signOutAndDelete;

  /// Signed out, but that text is still on the device.
  String get unsavedTextLeft;

  /// The settings about the person.
  String get settingsOfYou;

  /// The settings about the household and its server.
  String get settingsOfHome;

  /// The settings about the app.
  String get settingsOfApp;

  /// The account's row when it has no name.
  String get signedInUnnamed;

  /// The account's row.
  String signedInAs(String name);

  /// The button while signing out.
  String get signingOut;

  /// Signing out did not start.
  String get signOutBusy;

  /// The sign-in is still on the device.
  String get signOutKeptSignIn;

  /// Something unexpected stopped signing out.
  String get signOutUnfinished;

  /// Copies the address of [app], or of the server when it is null.
  String copyAddress(String? app);

  /// The address of an app or the server was copied.
  String addressCopied({required bool app});

  /// The device refused the copy.
  String addressNotCopied({required bool app});

  /// Shares the address of [app], or of the server when it is null.
  String shareAddress(String? app);

  /// The device did not open its share sheet.
  String get shareNotOpened;

  /// Names the row of the household.
  String get household;

  /// Instead of the household's name while it loads.
  String get householdLoading;

  /// Instead of the household's name when the server names none.
  String get householdUnknown;

  /// What the row does, for a screen reader.
  String get chooseHousehold;

  /// The title of the chooser.
  String get switchHousehold;

  /// The field that narrows the chooser.
  String get filterHouseholds;

  /// Empties that field.
  String get clearHouseholdFilter;

  /// Nothing matches that field.
  String get noMatchingHouseholds;

  /// Marks the household in use, for a screen reader.
  String get currentHousehold;

  /// Reads the households again.
  String get refreshHouseholds;

  /// The households could not be read.
  String get householdsNotLoaded;

  /// The button that signs in again.
  String get signInOnceMore;

  /// The way to the members.
  String get householdMembers;

  /// What is behind [householdMembers].
  String get peopleAndRoles;

  /// The account left [household].
  String noLongerMember(String household);

  /// [household] opens only after a new sign-in.
  String householdNeedsSignIn(String household);

  /// The switch did not work.
  String householdNotSwitched(String household);

  /// Follows the reason a switch did not happen.
  String stillIn(String household);

  /// The way to the household's apps.
  String get apps;

  /// How many of them are turned on.
  String appsOn(int count);

  /// The way to the search.
  String get searchHousehold;

  /// The name of Files.
  String get files;

  /// The name of Photos.
  String get photos;

  /// The name of Music.
  String get music;

  /// The name of Tasks.
  String get tasks;

  /// The name of Calendar.
  String get calendar;

  /// The name of Contacts.
  String get contacts;

  /// Ends a list of names.
  String both(String first, String last);

  /// The way to the sessions.
  String get sessions;

  /// What is behind [sessions].
  String get sessionsMeaning;

  /// The way to the offline folder.
  String get offlineFolder;

  /// What is behind [offlineFolder].
  String get offlineFolderMeaning;

  /// The way to a verified copy of a folder.
  String get checkedCopy;

  /// What is behind [checkedCopy].
  String get checkedCopyMeaning;

  /// The way to the page that opens a link.
  String get openLink;

  /// What [openLink] takes; [files] when Files is on.
  String openLinkMeaning({required bool files});

  /// Heads the backup report.
  String get backups;

  /// The backup report could not be read.
  String get backupStatusFailed;

  /// Reads the backup report after it failed.
  String get backupStatusAgain;

  /// The server knows of no backup.
  String get noBackup;

  /// What to do about [noBackup].
  String get noBackupAdvice;

  /// No backup worked so far.
  String get noGoodBackup;

  /// The last backup that worked.
  String lastGoodBackup(String when);

  /// The last update copied the database before changing it.
  String lastUpdateCopied(String when);

  /// The last update had no destination for a copy of the database.
  String lastUpdateNoDestination(String when);

  /// The last update ran without the copy step.
  String lastUpdateNoStep(String when);

  /// The last update could not make its copy; [reason] says why, when known.
  String lastUpdateWithoutCopy(String when, String? reason);

  /// No backup ran for too long.
  String get backupsStopped;

  /// The storage of the backups is full.
  String get backupFull;

  /// The last backup did not work.
  String get backupFailed;

  /// Reads the backup report again.
  String get checkAgain;

  /// Shows [recoverySteps].
  String get howToRecover;

  /// Hides [recoverySteps].
  String get hideRecovery;

  /// How to restore a server from a backup.
  String get recoverySteps;

  /// The name of Hub's first page.
  String get home;

  /// The name of the page with the account and the settings.
  String get settings;

  /// The way there from Home.
  String get accountAndSettings;

  /// The name of the search.
  String get search;

  /// Heads the running tasks, for a screen reader.
  String get tasksInProgress;

  /// Goes back to [app], where a task is running.
  String returnTo(String app);

  /// Somebody turned [app] off.
  String turnedOff(String app);

  /// While Hub opens another household.
  String switchingTo(String household);

  /// Hub now shows [household].
  String switchedTo(String household);

  /// Hub now shows [household], but web data of the one before is still there.
  String switchedWithDataLeft(String household);

  /// The bell, with how many notices are unread.
  String notifications(int unread);

  /// The bell when it stops counting at [count].
  String notificationsOver(int count);

  /// Greets at [hour]; [name] is empty when the server sent none.
  String greeting(int hour, String name);

  /// Home when no app is turned on.
  String get noApps;

  /// Heads what is on today.
  String get today;

  /// Says under the date how many [events] and [tasks] today holds, and whether all the tasks
  /// are [overdue]. Leaves out what there is none of.
  String todayLine(int events, int tasks, {required bool overdue});

  /// Leads to the [count] others of today in [app].
  String todayMore(int count, String app);

  /// An appointment that takes the whole day.
  String get allDay;

  /// When an appointment from an earlier day ends today.
  String until(String time);

  /// Somebody's birthday.
  String get birthday;

  /// An appointment without a title.
  String get untitledEvent;

  /// A task whose day is over; its date follows.
  String get overdue;

  /// A task for today.
  String get dueToday;

  /// A task that nobody was given.
  String get assignedToNobody;

  /// How many, without counting past nine.
  @protected
  String upToNine(int count) => count > 9 ? '9+' : '$count';

  /// Heads the files changed last.
  String get recentFiles;

  /// The person's own space in Files, where a file lies.
  String get ownFiles;

  /// The own space of somebody else, where a file lies; [owner] is null when the person may
  /// not see the name.
  String filesOf(String? owner);

  /// When something changed; [age] comes from [ago] or is a date.
  String changed(String age);

  /// How long ago, for less than a week.
  String ago(Duration gap);

  /// A [date] without its year, and the [year].
  String dateIn(String date, int year);

  /// Heads the new photos; [person] is null when several people added them.
  String newPhotos(String? person);

  /// How many photos are new in [album].
  String newIn(int count, String album);

  /// Opens that album.
  String get openAlbum;

  /// How Hub runs an app itself, without a web page.
  String get runsNative;

  /// How Hub runs the web page of an app.
  String get runsWeb;

  /// An app that only a browser opens.
  String get runsInBrowser;

  /// How an app runs and its version.
  String appDetails(String mode, String version);

  /// The title of the list of apps.
  String get appList;

  /// Reads the list of apps again.
  String get refreshApps;

  /// While that goes on.
  String get refreshingApps;

  /// The household has no app turned on.
  String get noAppsOn;

  /// What will be in the empty list.
  String get noAppsOnMeaning;

  /// The field that narrows the list.
  String get filterApps;

  /// Empties that field.
  String get clearAppFilter;

  /// Nothing matches that field.
  String get noMatchingApps;

  /// An app that is turned off.
  String get offForHousehold;

  /// Turns an app on.
  String get turnOn;

  /// [turnOn] for a screen reader.
  String turnOnApp(String app);

  /// The person may not turn [app] on.
  String turnOnDenied(String app);

  /// The server still deletes the data of [app].
  String turnOnWaits(String app);

  /// [app] stayed off for another reason.
  String turnOnFailed(String app);

  /// Shows a running app.
  String get openInHub;

  /// [openInHub] for a screen reader.
  String openAppInHub(String app);

  /// Opens an app in the browser.
  String get openInBrowser;

  /// [openInBrowser] for a screen reader.
  String openAppInBrowser(String app);

  /// The browser did not open.
  String notOpenedInBrowser(String app);

  /// [tryAgain] for a screen reader.
  String tryAgainWith(String app);

  /// What an app does that Hub cannot show.
  String get opensInBrowser;

  /// Follows the reason why Hub does not show the app.
  String get itOpensInBrowser;

  /// Before the person works in the browser.
  String get browserIsSeparate;

  /// Copies a link that opens an app in Hub.
  String get copyShortcut;

  /// [copyShortcut] for a screen reader.
  String copyShortcutFor(String app);

  /// After [copyShortcut].
  String get shortcutCopied;

  /// [copyShortcut] did not work.
  String get shortcutNotCopied;

  /// While an app starts.
  String openingApp(String app);

  /// Hub kept [app] closed on purpose.
  String appNotOpened(String app);

  /// [app] did not start.
  String appCannotOpen(String app);

  /// The web sign-in belongs to somebody else.
  String get webSignInDiffers;

  /// The server answered for somebody else.
  String get answerDiffers;

  /// What to do when an app did not start.
  String get checkConnection;

  /// The sign-in for [app] is over.
  String appSignInEnded(String app);

  /// The sign-in is older than [app].
  String appAddedLater(String app);

  /// The person may not use [app].
  String noAccess(String app);

  /// What to do about [noAccess].
  String noAccessMeaning(String app);

  /// This server has no page of [app] for Hub.
  String appNotInHub(String app);

  /// The household has no [app].
  String appNotOffered(String app);

  /// [app] is newer than Hub.
  String appNeedsUpdate(String app);

  /// The page of [app] ended.
  String appClosed(String app);

  /// Why it ended.
  String get webSessionEnded;

  /// Old sign-in data is still on the device.
  String get oldWebDataLeft;

  /// The page a person left is still being closed, so no new one was opened.
  String get lastPageOpen;

  /// Hub could not show a web page.
  String get noWebView;

  /// Opens which notices the person gets.
  String get notificationSettings;

  /// The title of the page with the switches; short enough for a narrow bar.
  String get chooseNotifications;

  /// While the notices are read.
  String get loadingNotifications;

  /// The notices could not be read.
  String get notificationsNotLoaded;

  /// The next notices could not be read.
  String get moreNotificationsNotLoaded;

  /// The notices on screen are from before.
  String get notificationsNotRefreshed;

  /// Marks every notice read.
  String get markAllRead;

  /// [markAllRead] did not work.
  String get notMarkedRead;

  /// There is no notice.
  String get noNotifications;

  /// Reads the next notices.
  String get showMore;

  /// Who caused a notice.
  String fromPerson(String name);

  /// Whoever caused a notice is no longer a member.
  String get fromFormerMember;

  /// A notice nobody has opened, for a screen reader.
  String get unread;

  /// Removes a notice, for a screen reader.
  String dismiss(String notice);

  /// [dismiss] did not work.
  String get notDismissed;

  /// What a notice is about no longer exists.
  String get noLongerAvailable;

  /// What a notice is about could not be opened.
  String get notOpened;

  /// While the switches are read.
  String get loadingNotificationSettings;

  /// The switches could not be read.
  String get notificationSettingsNotLoaded;

  /// A switch went back.
  String get settingNotChanged;

  /// No app sends notices.
  String get nothingToSwitch;

  /// Above the switches.
  String get notifyAbout;

  /// The field for the search.
  String get searchWords;

  /// Starts the search.
  String get startSearch;

  /// The search got no answer.
  String get notSearched;

  /// A result did not open.
  String get resultNotOpened;

  /// Hub has no page for some of the results.
  String get someResultsElsewhere;

  /// Reads the next results.
  String get nextResults;

  /// Nothing matches the search.
  String get noMatches;

  /// Where a person keeps what only they see: their own calendar or address book.
  String get privatePlace;

  /// The title of an event without one.
  String get untitled;

  /// A file that opens as a note.
  String get note;

  /// A list of tasks.
  String get taskList;

  /// An album of photos or music.
  String get album;

  /// Somebody in the photos.
  String get person;

  /// A piece of music.
  String get track;

  /// Who plays the music.
  String get artist;

  /// The apps could not be read.
  String get appsNotLoaded;

  /// The apps on screen are from before.
  String get appsNotRefreshed;

  /// Opens the folder kept on this Mac.
  String get openOfflineFolder;

  /// A folder whose local or background stop finished.
  String get endedFolder;

  /// Where [name] was previously kept and what happens to local edits there.
  String endedFolderValue(String name);

  /// Another app shared more than Hub reads.
  String get sharedTooLong;

  /// The field for a link.
  String get link;

  /// Empties that field.
  String get clearLink;

  /// Drops the words around a link in the field.
  String get useLinkOnly;

  /// While a link opens.
  String get opening;

  /// Shows the address inside a shortcut link.
  String get reviewShortcut;

  /// Opens a link.
  String get open;

  /// What a link shows, for [copyAddress] and the like.
  String fileOrFolder({required bool folder});

  /// A link did not open, for no known reason.
  String get linkNotOpened;

  /// The browser did not take a link.
  String get linkNotInBrowser;

  /// What another app handed over is not a link for Hub. It never repeats the link.
  String get linkNotForHub;

  /// The household changed while the page was open.
  String get linkInOtherHousehold;

  /// The app of a link has no destination.
  String get appHasNoTab;

  /// Music cannot play here.
  String get noMusicHere;

  /// Without Files, only the address of an app opens.
  String get pasteAppAddress;

  /// The household has no Files.
  String get noFilesHere;

  /// What to put in the field for a link, on the server at [host]. [shared]: another app filled it.
  String linkIntro({
    required String host,
    required bool shared,
    required bool files,
    required bool photos,
    required bool music,
  });

  /// Why a link did not open. [host] is the signed-in server's own and [household] the name of its
  /// household, if known, never anything from the link. [pasted] is false for a link another app
  /// handed over, which nobody pasted.
  String linkRefused(
    FilesLinkRefusal refusal, {
    required String host,
    String? household,
    bool pasted = true,
  });
}
