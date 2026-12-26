import 'package:flutter/widgets.dart';
import 'package:stube_api/stube_api.dart';

/// The web contract version the native contract mirrors (`@stube/sdk`'s
/// `CONTRACT_VERSION`); the app reports it as `NativeModuleContext.contractVersion`.
const String webContractVersion = '1.4.0';

/// The first web contract with `Intent.uploads`. A bundle that reads the claims
/// declares a range that starts here, which is how an app knows before it
/// uploads anything (mobile-apps amendment A17).
const String uploadsContractVersion = '1.3.0';

/// Stops a subscription or releases a registration.
typedef Unsubscribe = void Function();

/// A Stube object as modules pass it around: in intents and object lookups.
class ObjectRef {
  /// Creates a reference to the object with global [id] of [type].
  const ObjectRef({
    required this.id,
    required this.type,
    this.title,
    this.mime,
    this.deepLink,
  });

  /// A reference known only by its global [id]; opening it resolves it first.
  const ObjectRef.unresolved(this.id)
    : type = '',
      title = null,
      mime = null,
      deepLink = null;

  /// A global id, `stube:<module>:<type>:<uuid>`.
  final String id;

  /// `<module>/<type>`, matching the id; empty while unresolved.
  final String type;

  /// A display title, when known.
  final String? title;

  /// The media type of the object's content, when it has one.
  final String? mime;

  /// The module-qualified client route (`/files/folder/<id>`), when known.
  final String? deepLink;
}

/// The module a native context belongs to.
class ModuleInfo {
  /// Creates the identity of module [id] at [version].
  const ModuleInfo({required this.id, required this.version});

  /// The module id, such as `photos`.
  final String id;

  /// The module's version on the server.
  final String version;
}

/// Whether a session belongs to a signed-in person or to a share link.
enum SessionKind {
  /// A signed-in account.
  user,

  /// A public share link.
  link,
}

/// Who the module runs for.
class SessionInfo {
  /// Creates the session a module runs in.
  const SessionInfo({
    required this.kind,
    required this.accountId,
    required this.householdId,
    required this.role,
    required this.displayName,
    required this.locale,
    required this.timeZone,
    required this.scopes,
  });

  /// A person or a share link.
  final SessionKind kind;

  /// The account's global id; null for a share link.
  final String? accountId;

  /// The household's global id.
  final String householdId;

  /// The role in the household: `owner`, `admin` or `member`.
  final String role;

  /// The person's display name.
  final String displayName;

  /// The language tag the app shows.
  final String locale;

  /// The IANA time zone name.
  final String timeZone;

  /// The scopes of the household token.
  final List<String> scopes;
}

/// The colour scheme in effect.
enum ThemeScheme {
  /// Light surfaces.
  light,

  /// Dark surfaces.
  dark,
}

/// The contrast preference in effect.
enum ThemeContrast {
  /// The default contrast.
  normal,

  /// Increased contrast.
  more,
}

/// What a module needs to match the host's look.
class ThemeState {
  /// Creates a theme snapshot.
  const ThemeState({
    required this.scheme,
    required this.contrast,
    required this.reducedMotion,
  });

  /// Light or dark.
  final ThemeScheme scheme;

  /// Normal or increased contrast.
  final ThemeContrast contrast;

  /// Whether the person asked to reduce motion.
  final bool reducedMotion;
}

/// What the event stream delivers to a subscriber.
sealed class CollectionEvent {
  const CollectionEvent();
}

/// Collections moved to new states.
final class CollectionsChanged extends CollectionEvent {
  /// Creates the event; [changed] maps `<module>/<type>` to state per household.
  const CollectionsChanged(this.changed);

  /// The collections that changed and their new states.
  final Map<String, Map<String, String>> changed;
}

/// The stream lost its place; the subscriber reloads what it shows.
final class CollectionsReset extends CollectionEvent {
  /// Creates the event.
  const CollectionsReset();
}

/// The shared event stream, filtered to collections.
abstract interface class EventAccess {
  /// Events for [collections] (`<module>/<type>`) until the subscription is
  /// cancelled.
  Stream<CollectionEvent> subscribe(Iterable<String> collections);
}

/// Opening and looking up objects by global id.
abstract interface class ObjectAccess {
  /// Opens [ref] in the module that shows it.
  ///
  /// Resolution fails for invisible objects. For a supplied deep link, the
  /// destination checks visibility when it loads the object. If no eligible
  /// module can display the object, nothing opens.
  Future<void> open(ObjectRef ref, {String? mime});

  /// The summaries of the visible objects among [ids], in request order.
  Future<List<ObjectRef>> resolve(List<String> ids);

  /// Lets the person save the file [ref] names where they choose, with the
  /// platform's own save dialog (contract 1.2.0).
  ///
  /// Only the id is used; the app reads the bytes with the person's session.
  /// Cancelling the dialog answers `saved: false`, which is not an error.
  Future<SaveResult> save(ObjectRef ref);
}

/// What [ObjectAccess.save] answers.
final class SaveResult {
  /// Creates the answer.
  const SaveResult({required this.saved});

  /// False when the person cancelled.
  final bool saved;
}

/// Drag and drop between modules.
///
/// One module is visible at a time, so the app answers only `offer`; a Flutter
/// module drags within itself with Flutter's own widgets.
abstract interface class DragAndDrop {
  /// False: pointer dragging between modules does not exist on a phone.
  bool get pointerDrag;

  /// Opens the app's "Send to…" sheet for [items].
  void offer(List<ObjectRef> items);
}

/// Background surfaces of this module.
abstract interface class BackgroundControl {
  /// Starts surface [surfaceId], handing it [input].
  Future<void> start(String surfaceId, {Object? input});

  /// Stops surface [surfaceId].
  void stop(String surfaceId);

  /// Whether surface [surfaceId] is running.
  bool running(String surfaceId);
}

/// One task's progress in the app's progress rows.
class TaskProgress {
  /// Creates a progress state; a null [total] is indeterminate.
  const TaskProgress({required this.label, required this.done, this.total});

  /// What the task is doing.
  final String label;

  /// Units finished.
  final int done;

  /// Units in all, or null when unknown.
  final int? total;
}

/// How a toast looks.
enum ToastKind {
  /// Neutral information.
  info,

  /// A completed action.
  success,

  /// A failure.
  error,
}

/// An action a toast offers.
class ToastAction {
  /// Creates an action labelled [label] that calls [run].
  const ToastAction({required this.label, required this.run});

  /// The action's text.
  final String label;

  /// Runs when the person taps the action.
  final void Function() run;
}

/// How a toast is shown.
class ToastOptions {
  /// Creates the options.
  const ToastOptions({this.kind = ToastKind.info, this.action});

  /// The toast's kind.
  final ToastKind kind;

  /// An optional action.
  final ToastAction? action;
}

/// The module's place in the app: always fullscreen on a phone.
abstract interface class WindowHandle {
  /// `w_<uuidv7>`, stable while the module stays mounted.
  String get id;

  /// Native modules always fill the screen.
  String get presentation;

  /// Sets the title the app shows for the module.
  void setTitle(String title);

  /// Sets the badge count, or clears it with null.
  void setBadge(int? count);

  /// Leaves the module.
  void close();

  /// Registers a guard that runs before the app leaves the module; an answer
  /// of `false` keeps it open.
  Unsubscribe onBeforeClose(Future<bool> Function() guard);
}

/// A module-relative route (`/folder/<id>`); `basePath + path` is the URL.
class ModuleRoute {
  /// Creates a route with [path] and [query].
  const ModuleRoute({required this.path, this.query = const {}});

  /// The module-relative path, `/` for the module's root.
  final String path;

  /// The query parameters.
  final Map<String, String> query;
}

/// Why a module was opened with objects or files.
sealed class ModuleIntent {
  const ModuleIntent();
}

/// Open these objects.
final class OpenIntent extends ModuleIntent {
  /// Creates an intent to open [objects].
  const OpenIntent(this.objects);

  /// The objects to open.
  final List<ObjectRef> objects;
}

/// A file shared into the app.
class SharedFile {
  /// Creates a reference to the file at [path].
  const SharedFile({required this.name, required this.path, this.mime});

  /// The file's name.
  final String name;

  /// Where the app stored the file.
  final String path;

  /// The media type, when the sender gave one.
  final String? mime;
}

/// Share these objects or files with the module.
final class ShareIntent extends ModuleIntent {
  /// Creates an intent sharing [objects] and [files].
  const ShareIntent({this.objects = const [], this.files = const []});

  /// Objects shared from another module.
  final List<ObjectRef> objects;

  /// Files shared from the operating system.
  final List<SharedFile> files;
}

/// What the app hands a native module: the Dart twin of the web
/// `ModuleContext` (mobile-apps design D9).
///
/// Every member of the web contract has a Dart member here. `signal` is
/// [disposed] and `onRouteChange` is [routeChanges]; `theme.onChange` is
/// [themeChanges].
abstract interface class NativeModuleContext {
  /// The host's web contract version, always a string such as `1.1.0`.
  String get contractVersion;

  /// The module's id and version.
  ModuleInfo get module;

  /// The module's URL prefix, such as `/app/photos`.
  String get basePath;

  /// Who the module runs for.
  SessionInfo get session;

  /// The authenticated API client for this household.
  StubeClient get api;

  /// The theme now.
  ThemeState get theme;

  /// Emits whenever [theme] changes.
  Stream<ThemeState> get themeChanges;

  /// The shared event stream.
  EventAccess get events;

  /// Opening and resolving objects.
  ObjectAccess get objects;

  /// Moving objects between modules.
  DragAndDrop get dnd;

  /// This module's background surfaces.
  BackgroundControl get background;

  /// Reports a long-running task; null ends it.
  void progress(String taskId, TaskProgress? state);

  /// Shows [message] briefly.
  void toast(String message, {ToastOptions? options});

  /// Opens module [moduleId], at [path] when given.
  Future<void> openModule(String moduleId, {String? path});

  /// Completes when this mount ends (the web `signal`).
  Future<void> get disposed;

  /// The module's place in the app.
  WindowHandle get window;

  /// The module-relative route now.
  ModuleRoute get route;

  /// Emits whenever [route] changes.
  Stream<ModuleRoute> get routeChanges;

  /// Moves to module-relative [path]; [replace] swaps the current entry.
  void navigate(String path, {bool replace = false});

  /// Why the module was opened, if it was opened with objects or files.
  ModuleIntent? get intent;
}

/// A module that ships a Flutter package and runs in the app natively.
abstract interface class NativeModule {
  /// The module id, such as `photos`.
  String get id;

  /// The web contract range the module was written for, such as `^1`.
  String get contract;

  /// Builds the module's UI.
  Widget build(BuildContext context, NativeModuleContext ctx);
}
