import 'dart:async';
import 'dart:convert';

import 'contract.dart';
import 'module_navigation_policy.dart';
import 'module_routes.dart';
import 'object_opener.dart';
import 'object_saver.dart' show SaveTextTooLarge, encodeSaveText;
import 'upload_claims.dart';

/// The name of the JavaScript channel the host page posts to.
const bridgeChannelName = 'StubeBridge';

/// The largest message the page may post; anything bigger is dropped.
const _maxMessageLength = 256 * 1024;

/// The largest encoded `objects.saveText` message; every other method keeps
/// [_maxMessageLength].
const _maxSaveTextMessageLength = 2 * 1024 * 1024;

/// Saves a page-made table: its name and validated UTF-8 bytes.
typedef SaveTextHandler = Future<bool> Function({
  required String name,
  required List<int> bytes,
});

/// The codes a page may fail with; any other code is read as `mount-failed`.
const pageFailureCodes = {
  'needs-newer-app',
  'session-unavailable',
  'session-unverified',
  'session-mismatch',
  'mount-failed',
  'uploads-denied',
  'uploads-stale',
};

/// The longest toast message the app shows.
const _maxToastLength = 500;

/// A global object id, `stube:<module>:<type>:<uuid>`, as the page may name one.
final _objectId = RegExp(r'^stube:[a-z0-9_-]+:[a-z0-9_-]+:[A-Za-z0-9-]+$');

/// The longest task id and progress label the app shows, and how many tasks a
/// page may have live at once.
const _maxTaskIdLength = 128;
const _maxProgressLabelLength = 200;
const _maxLiveTasks = 16;

/// Whole numbers a JSON page can state exactly.
const _maxCount = 9007199254740991;

/// What the app does for the members of the module's context that a bundle can
/// call without any user interface of the app's own.
///
/// Every service the bridge answers with `unavailable` is missing here on
/// purpose: `events.subscribe`, `objects.resolve`, `dnd.offer` and
/// `background.*` need the app's event stream and sheets
/// (mobile-apps task 24.3). A window member, `objects.open`, `openModule`, `toast` or `progress`
/// whose callback is null answers `unavailable` too.
final class ModuleBridgeHandlers {
  /// Creates the handlers of one mounted module.
  const ModuleBridgeHandlers({
    required this.verifySession,
    required this.onReady,
    required this.onFailed,
    required this.onUnauthenticated,
    required this.onNavigate,
    this.onTitle,
    this.onBadge,
    this.onClose,
    this.onToast,
    this.onOpenObject,
    this.onOpenModule,
    this.onSaveObject,
    this.onSaveText,
    this.onProgress,
    this.onTakeUploads,
    this.onOpenLink,
  });

  /// Whether the web session the page read from `GET /bff/session` belongs to
  /// the account and household this mount was opened for. The page asks before
  /// it imports the bundle, so a bundle never runs in another person's session.
  final bool Function(String accountId, String householdId) verifySession;

  /// The bundle mounted; [route] is the module-relative route it shows.
  final void Function(String route) onReady;

  /// The page could not mount the bundle; [code] is one of [pageFailureCodes].
  final void Function(String code, String message) onFailed;

  /// A same-origin API call answered 401 `urn:stube:problem:unauthenticated`,
  /// or the web session is gone.
  final void Function() onUnauthenticated;

  /// The module navigated to the module-relative [path] (`ctx.navigate`); the
  /// app records `/app/<module><path>` and its back stack.
  final void Function(String path, {required bool replace}) onNavigate;

  /// `ctx.window.setTitle`.
  final void Function(String title)? onTitle;

  /// `ctx.window.setBadge`; null clears it.
  final void Function(int? count)? onBadge;

  /// `ctx.window.close`: the module asks the app to leave it.
  final void Function()? onClose;

  /// `ctx.toast`: show [message] as a transient notice. The toast's `action`
  /// closure cannot cross the channel, so only the kind arrives (task 24.3b).
  final void Function(String message, ToastKind kind)? onToast;

  /// `ctx.objects.open`: shows the object with global id `id`. Only the id
  /// arrives: whatever else the page says about the object is not trusted.
  ///
  /// Throws [ObjectNotFound] when the household cannot see it and
  /// [NoModuleForObject] when nothing here shows it; any other failure answers
  /// `failed` without its detail.
  final Future<void> Function(String id)? onOpenObject;

  /// `ctx.openModule`: shows the app `moduleId` at its own route `path`, and answers whether it
  /// did. False answers `unavailable`; the page's words are not trusted, so accept only the
  /// routes the app knows.
  final bool Function(String moduleId, String? path)? onOpenModule;

  /// `ctx.objects.save`: lets the person save the file with global id `id` where
  /// they choose, and answers whether they did (false when they cancelled). Only
  /// the id arrives; the name, the bytes and the destination are the app's.
  ///
  /// Throws [ObjectNotFound] when the household cannot see the object and
  /// [ObjectNotSavable] when it has no file to save; any other failure answers
  /// `failed` without its detail. One save runs at a time, so a second request
  /// is refused as `busy` instead of opening a second dialog.
  final Future<bool> Function(String id)? onSaveObject;

  /// `ctx.objects.saveText`: saves validated [bytes] of a page-made `text/csv`
  /// table under [name], answering whether the person saved it (false on
  /// cancel). Only the name, exact type and up to 1 MiB of UTF-8 text arrive;
  /// the app chooses the path. Shares [onSaveObject]'s one save at a time lock.
  /// A table over the limit answers `too-large`.
  final SaveTextHandler? onSaveText;

  /// `ctx.progress`: [state] is the validated state of [taskId], or null when
  /// the module ended the task (task 24.3b.2). Only a verified page's reports
  /// arrive.
  final void Function(String taskId, TaskProgress? state)? onProgress;

  /// `uploads.take`: the claims of the share this page was mounted for, handed
  /// over once (A17). The bridge asks only after the session is verified, before
  /// the module is ready and once per page; the callback decides whether these
  /// claims are for this page, account, household and module and whether they
  /// are still usable.
  ///
  /// Throws [UploadsRefused] to answer `denied` or `stale`; any other failure
  /// answers `failed`. A null callback answers `unavailable`, so a page never
  /// believes it has claims.
  final List<UploadClaim> Function()? onTakeUploads;

  /// `links.open`: a person tapped a link to one number (`tel:`) or one mail
  /// address (`mailto:`) in the page.
  final void Function(Uri uri)? onOpenLink;
}

/// The app's end of the `StubeBridge` channel for one module.
///
/// Messages are JSON `{id, method, args}`; every one is answered with
/// `window.__stubeBridgeReply(id, {result} | {error: {code, message}})`. Only
/// the methods the web contract's `ModuleContext` has are known; an unknown
/// method, a malformed message or bad arguments never reach a handler. A known
/// service the app lacks answers `unavailable` and is counted in
/// [unavailable], so a missing service is visible to the app and to tests.
final class ModuleBridge {
  /// Creates the bridge of [moduleId], whose replies [run] sends to the page
  /// as JavaScript.
  ModuleBridge({
    required this.moduleId,
    required this._handlers,
    required this._run,
    this._linkKey,
    this.closeAnswerTimeout = const Duration(seconds: 5),
  });

  /// The module this bridge serves, as in `/app/<moduleId>`.
  final String moduleId;

  /// How long the page's `onBeforeClose` guards may take to answer.
  final Duration closeAnswerTimeout;

  final ModuleBridgeHandlers _handlers;
  final Future<void> Function(String script) _run;

  /// The page's [HostPageConfig.linkKey]. Without one no link opens.
  final String? _linkKey;
  final _unavailable = <String, int>{};
  final _closeAnswers = <String, Completer<bool>>{};
  var _tokens = 0;
  var _closed = false;
  var _verifyAsked = false;
  var _verified = false;
  var _ready = false;
  final _tasks = <String>{};
  var _saving = false;
  var _uploadsAsked = false;

  /// Calls the app refused as `unavailable`, by method, since the page loaded.
  Map<String, int> get unavailable => Map.unmodifiable(_unavailable);

  /// Services of the web contract that need the app's own surfaces (24.3).
  static const _notYetProvided = {
    'events.subscribe',
    'events.unsubscribe',
    'objects.resolve',
    'dnd.offer',
    'background.start',
    'background.stop',
  };

  /// Handles one page message; never throws.
  void receive(String raw) {
    if (_closed || raw.length > _maxSaveTextMessageLength) return;
    final Object? message;
    try {
      message = jsonDecode(raw);
    } on FormatException {
      return;
    }
    if (message is! Map<String, Object?>) return;
    final id = message['id'];
    final method = message['method'];
    final args = message['args'] ?? const <String, Object?>{};
    if (id is! int || method is! String || args is! Map<String, Object?>) {
      return;
    }
    if (raw.length > _maxMessageLength && method != 'objects.saveText') return;
    unawaited(_answer(id, method, args));
  }

  /// Pushes the new theme: `scheme` (`light`, `dark`), `contrast` (`normal`,
  /// `more`) and `reducedMotion`.
  Future<void> pushTheme({
    required String scheme,
    required String contrast,
    required bool reducedMotion,
    required double textScale,
  }) => _push('theme', {
    'scheme': scheme,
    'contrast': contrast,
    'reducedMotion': reducedMotion,
    'textScale': textScale,
  });

  /// The route changed outside the module (the back gesture); [path] is
  /// module-relative.
  Future<void> pushRoute(String path) {
    appRoute(moduleId, path);
    return _push('route', {'path': path});
  }

  /// Asks the module's `onBeforeClose` guards; true when the app may leave.
  ///
  /// A guard that does not answer within [closeAnswerTimeout] does not keep
  /// the person in the module.
  Future<bool> requestClose() async {
    if (_closed) return true;
    final token = 'c${++_tokens}';
    final answer = _closeAnswers[token] = Completer<bool>();
    try {
      await _push('beforeClose', {'token': token});
      return await answer.future.timeout(
        closeAnswerTimeout,
        onTimeout: () => true,
      );
    } finally {
      _closeAnswers.remove(token);
    }
  }

  /// Tells the module to unmount.
  Future<void> pushUnmount() => _push('unmount', const {});

  /// Stops answering: late messages are dropped.
  void close() {
    _closed = true;
    for (final answer in _closeAnswers.values) {
      if (!answer.isCompleted) answer.complete(true);
    }
  }

  Future<void> _push(String type, Map<String, Object?> payload) async {
    if (_closed) return;
    await _run(
      'window.__stubeBridgePush(${jsonEncode(type)}, ${jsonEncode(payload)})',
    );
  }

  Future<void> _answer(int id, String method, Map<String, Object?> args) async {
    Map<String, Object?> reply;
    try {
      final result = _dispatch(method, args);
      reply = {'result': result is Future ? await result : result};
    } on _Refusal catch (refusal) {
      reply = {
        'error': {'code': refusal.code, 'message': refusal.message},
      };
    } on Object {
      reply = {
        'error': {'code': 'failed', 'message': '$method failed'},
      };
    }
    if (_closed) return;
    try {
      await _run(
        'window.__stubeBridgeReply(${jsonEncode(id)}, ${jsonEncode(reply)})',
      );
    } on Object {
      // The page is gone; nobody is waiting for the answer.
    }
  }

  Object? _dispatch(String method, Map<String, Object?> args) {
    switch (method) {
      case 'session.verify':
        if (_verifyAsked) {
          throw const _Refusal('out-of-order', 'The session was checked');
        }
        _verifyAsked = true;
        final matches = _handlers.verifySession(
          _text(args, 'accountId', max: 200),
          _text(args, 'householdId', max: 200),
        );
        if (!matches) {
          throw const _Refusal(
            'session-mismatch',
            'The web session is not this account in this household',
          );
        }
        _verified = true;
        return {'verified': true};
      case 'ready':
        final route = _text(args, 'route', max: 2048);
        if (!_verified || _ready) {
          throw const _Refusal('out-of-order', 'The session is not verified');
        }
        _ready = true;
        _handlers.onReady(route);
      case 'failed':
        if (_ready) throw const _Refusal('out-of-order', 'Already mounted');
        final code = _text(args, 'code', max: 64);
        _handlers.onFailed(
          pageFailureCodes.contains(code) ? code : 'mount-failed',
          _text(args, 'message', max: 512),
        );
      case 'unauthenticated':
        _handlers.onUnauthenticated();
      case 'navigate':
        final path = _text(args, 'path', max: 2048);
        try {
          appRoute(moduleId, path);
        } on ArgumentError {
          throw const _Refusal(
            'invalid-argument',
            'Not a module-relative path',
          );
        }
        _handlers.onNavigate(path, replace: args['replace'] == true);
      case 'beforeClose.answer':
        final answer = _closeAnswers[_text(args, 'token', max: 32)];
        if (answer != null && !answer.isCompleted) {
          answer.complete(args['allow'] != false);
        }
      case 'window.setTitle':
        _window(_handlers.onTitle, method)(_text(args, 'title', max: 200));
      case 'window.setBadge':
        final count = args['count'];
        if (count != null && (count is! int || count < 0)) {
          throw const _Refusal(
            'invalid-argument',
            'count must be a count or null',
          );
        }
        _window(_handlers.onBadge, method)(count as int?);
      case 'window.close':
        _window(_handlers.onClose, method)();
      case 'toast':
        final show = _window(_handlers.onToast, method);
        final kind = ToastKind.values.asNameMap()[args['kind']];
        if (kind == null) {
          throw const _Refusal('invalid-argument', 'Not a toast kind');
        }
        final message = _text(args, 'message', max: _maxToastLength);
        if (message.isEmpty) {
          throw const _Refusal('invalid-argument', 'A toast needs a message');
        }
        show(message, kind);
      case 'objects.open':
        final open = _window(_handlers.onOpenObject, method);
        if (!_ready) {
          throw const _Refusal('out-of-order', 'The module is not mounted');
        }
        return _openObject(open, _objectIdOf(args['object']));
      case 'openModule':
        final open = _window(_handlers.onOpenModule, method);
        if (!_ready) {
          throw const _Refusal('out-of-order', 'The module is not mounted');
        }
        final path = args['path'] == null
            ? null
            : _text(args, 'path', max: 2048);
        if (!open(_text(args, 'moduleId', max: 64), path)) {
          _unavailableHere(method);
        }
      case 'links.open':
        final open = _window(_handlers.onOpenLink, method);
        final url = _text(args, 'url', max: 512);
        if (!_ready || _linkKey == null || args['key'] != _linkKey) {
          throw const _Refusal('denied', 'Only a tapped link opens');
        }
        if (!ModuleNavigationPolicy.reachesOnePerson(url)) {
          throw const _Refusal('invalid-argument', 'Not one number or address');
        }
        open(Uri.parse(url));
      case 'objects.save':
        final save = _window(_handlers.onSaveObject, method);
        if (!_ready) {
          throw const _Refusal('out-of-order', 'The module is not mounted');
        }
        return _saveObject(save, _objectIdOf(args['object']));
      case 'objects.saveText':
        final save = _window(_handlers.onSaveText, method);
        if (!_ready) {
          throw const _Refusal('out-of-order', 'The module is not mounted');
        }
        final name = _text(args, 'name', max: 1024);
        final type = _text(args, 'type', max: 64);
        final text = args['text'];
        if (text is! String) {
          throw const _Refusal('invalid-argument', 'text must be text');
        }
        final List<int> bytes;
        try {
          bytes = encodeSaveText(type, text);
        } on SaveTextTooLarge {
          throw const _Refusal('too-large', 'The table is too large to save');
        } on ArgumentError {
          throw const _Refusal(
            'invalid-argument',
            'Only valid UTF-8 text/csv is accepted',
          );
        }
        return _saveText(save, name, bytes);
      case 'uploads.take':
        final take = _window(_handlers.onTakeUploads, method);
        if (!_verified || _ready || _uploadsAsked) {
          throw const _Refusal(
            'out-of-order',
            'The claims are taken once, before the module mounts',
          );
        }
        _uploadsAsked = true;
        try {
          return {
            'uploads': [for (final claim in take()) claim.toJson()],
          };
        } on UploadsRefused catch (refused) {
          throw _Refusal(
            refused.refusal.name,
            refused.refusal == UploadsRefusal.stale
                ? 'The shared files can no longer be claimed'
                : 'There are no shared files for this page',
          );
        }
      case 'progress':
        final report = _window(_handlers.onProgress, method);
        if (!_verified) {
          throw const _Refusal('out-of-order', 'The session is not verified');
        }
        _progress(args, report);
      default:
        if (!_notYetProvided.contains(method)) {
          throw _Refusal('unknown-method', 'Unknown method');
        }
        _unavailableHere(method);
    }
    return null;
  }

  Never _unavailableHere(String method) {
    _unavailable.update(method, (n) => n + 1, ifAbsent: () => 1);
    throw _Refusal('unavailable', '$method is not available in this app yet');
  }

  /// The id the page named: a global id, or a reference carrying one. Nothing
  /// else of a reference is read.
  String _objectIdOf(Object? object) {
    final id = object is Map<String, Object?> ? object['id'] : object;
    if (id is! String || id.length > 200 || !_objectId.hasMatch(id)) {
      throw const _Refusal('invalid-argument', 'Not a global object id');
    }
    return id;
  }

  Future<Object?> _openObject(
    Future<void> Function(String id) open,
    String id,
  ) async {
    try {
      await open(id);
    } on ObjectNotFound {
      throw const _Refusal('not-found', 'The object cannot be opened');
    } on NoModuleForObject {
      throw const _Refusal('unsupported', 'No module here shows this object');
    }
    return null;
  }

  Future<Object?> _saveObject(
    Future<bool> Function(String id) save,
    String id,
  ) async {
    try {
      return await _oneSave(() => save(id));
    } on ObjectNotFound {
      throw const _Refusal('not-found', 'The object cannot be saved');
    } on ObjectNotSavable {
      throw const _Refusal('unsupported', 'This object has no file to save');
    }
  }

  Future<Object?> _saveText(
    SaveTextHandler save,
    String name,
    List<int> bytes,
  ) => _oneSave(() => save(name: name, bytes: bytes));

  Future<Object?> _oneSave(Future<bool> Function() save) async {
    if (_saving) throw const _Refusal('busy', 'A file is already being saved');
    _saving = true;
    try {
      return {'saved': await save()};
    } finally {
      _saving = false;
    }
  }

  void _progress(
    Map<String, Object?> args,
    void Function(String taskId, TaskProgress? state) report,
  ) {
    final taskId = _text(args, 'taskId', max: _maxTaskIdLength);
    if (taskId.isEmpty) {
      throw const _Refusal('invalid-argument', 'A task needs an id');
    }
    final raw = args['state'];
    if (raw == null && args.containsKey('state')) {
      _tasks.remove(taskId);
      report(taskId, null);
      return;
    }
    if (raw is! Map<String, Object?>) {
      throw const _Refusal(
        'invalid-argument',
        'state must be an object or null',
      );
    }
    final label = _text(raw, 'label', max: _maxProgressLabelLength);
    if (label.trim().isEmpty) {
      throw const _Refusal('invalid-argument', 'A task needs a label');
    }
    final done = _count(raw, 'done');
    final total = raw['total'] == null ? null : _count(raw, 'total');
    if (done == null) {
      throw const _Refusal('invalid-argument', 'done must be a whole count');
    }
    if (raw['total'] != null && total == null) {
      throw const _Refusal('invalid-argument', 'total must be a whole count');
    }
    if (!_tasks.contains(taskId) && _tasks.length >= _maxLiveTasks) {
      throw const _Refusal('invalid-argument', 'Too many tasks are running');
    }
    final state = TaskProgress(label: label, done: done, total: total);
    if (total != null && total > 0 && done >= total) {
      _tasks.remove(taskId);
    } else {
      _tasks.add(taskId);
    }
    report(taskId, state);
  }

  /// A whole, non-negative count, or null.
  int? _count(Map<String, Object?> args, String key) {
    final value = args[key];
    if (value is int) return value >= 0 && value <= _maxCount ? value : null;
    if (value is double &&
        value.isFinite &&
        value >= 0 &&
        value <= _maxCount &&
        value == value.truncateToDouble()) {
      return value.toInt();
    }
    return null;
  }

  T _window<T extends Function>(T? handler, String method) {
    if (handler != null) return handler;
    _unavailable.update(method, (n) => n + 1, ifAbsent: () => 1);
    throw _Refusal('unavailable', '$method is not available in this app yet');
  }

  String _text(Map<String, Object?> args, String key, {required int max}) {
    final value = args[key];
    if (value is! String || value.length > max) {
      throw _Refusal('invalid-argument', '$key must be text of at most $max');
    }
    return value;
  }
}

final class _Refusal implements Exception {
  const _Refusal(this.code, this.message);

  final String code;
  final String message;
}
