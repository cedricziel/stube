import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:path_provider/path_provider.dart';
import 'package:stube_core/desktop_folder.dart';
import 'package:stube_core/mac_journal.dart';
import 'package:stube_core/offline_draft.dart';
import 'package:stube_core/reviewed_edit.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'mac_edit_page.dart';
import 'mac_enrollment.dart';
import 'mac_remote_stop.dart';
import 'mac_snapshot.dart';
import 'mac_stop.dart';
import 'texts/hub_texts.dart';

// The binding is stored under this key alone, so another account or household
// can never find it.
String _scopeOf(AccountSession session, String household) =>
    digest(utf8.encode(jsonEncode([session.record.accountKey, household])));

File _lastHousehold(Directory storage) =>
    File('${storage.path}/last-household');

/// Remember which [household] the server last confirmed for this account.
void rememberHousehold(Directory storage, String household) {
  final file = _lastHousehold(storage);
  try {
    if (file.existsSync() && file.readAsStringSync() == household) return;
    storage.createSync(recursive: true);
    file.writeAsStringSync(household, flush: true);
  } on FileSystemException {
    // Only an offline restart needs it.
  }
}

/// The household of this account whose folder is paired on this Mac, without
/// asking the server. Null when the one last confirmed has none.
Future<String?> pairedHousehold(
  AccountSession session,
  Directory storage,
) async {
  var household = session.tokens.household;
  try {
    household ??= _lastHousehold(storage).readAsStringSync();
  } on FileSystemException {
    household = session.record.household;
  }
  if (household == null) return null;
  final binding = await _channel.invokeMapMethod<String, String>('current', {
    'scope': _scopeOf(session, household),
  });
  return binding == null ? null : household;
}

/// One private offline copy per account and household on this Mac.
class MacFolderPage extends StatefulWidget {
  /// Open the folder for the current household.
  const MacFolderPage({
    required this.storage,
    this.documents = getApplicationDocumentsDirectory,
    required this.session,
    required this.household,
    required this.httpClient,
    required this.isCurrent,
    required this.onAuthenticationFailure,
    this.unconfirmed = false,
    super.key,
  });

  /// [household] comes from [pairedHousehold], because no server has confirmed
  /// one since Hub started. The page ends when the server names another.
  final bool unconfirmed;

  /// Account-private metadata outside the editable folder.
  final Directory storage;

  /// Sandbox Documents, outside the paired directory.
  final Future<Directory> Function() documents;

  /// Signed-in member.
  final AccountSession session;

  /// Household active at navigation.
  final String household;

  /// Transport owned by the app.
  final http.Client httpClient;

  /// Whether the account route is still active.
  final bool Function() isCurrent;

  /// End a revoked session.
  final Future<void> Function(AccountSession) onAuthenticationFailure;
  @override
  State<MacFolderPage> createState() => _MacFolderState();
}

class _MacFolderState extends State<MacFolderPage> with _MacReceive {
  @override
  AccountSession get _session => widget.session;
  @override
  String get _household => widget.household;
  @override
  Directory get _storage => widget.storage;
  @override
  Future<Directory> Function() get _documents => widget.documents;
  @override
  void _describe(DateTime? checked, DraftCounts counts) {
    if (checked == null) {
      _summary =
          '${counts.pending} pending · ${counts.review} need review\nNo completed check yet.';
      return;
    }
    final local = checked.toLocal();
    final dates = MaterialLocalizations.of(context);
    _summary =
        '${counts.pending} pending · ${counts.review} need review\nLast check completed ${dates.formatShortDate(local)} ${dates.formatTimeOfDay(TimeOfDay.fromDateTime(local))}';
  }

  List<FilesNode> _choices = [];
  FilesNode? _choice;
  int _generation = 0;
  bool _busy = false, _stopping = false;
  String _message = '';
  @override
  bool _active(int run) => _currentRun(run) && _abort?.isCompleted != true;
  bool _currentRun(int run) =>
      mounted &&
      run == _generation &&
      widget.isCurrent() &&
      (widget.session.tokens.household ??
              (widget.unconfirmed ? widget.household : null)) ==
          widget.household;

  /// The server named another household than the one Hub assumed.
  bool get _replaced =>
      widget.unconfirmed &&
      widget.session.tokens.household != null &&
      widget.session.tokens.household != widget.household;
  void _showReplaced() => setState(() {
    _busy = _stopping = false;
    _endedFolder = null;
    // A stop that finished before the server answered stays finished.
    if (_message == _ended) {
      _message = _unshared;
      return;
    }
    _show(null);
    _summary = null;
    _message = 'Another household is active now. Your files are safe. Go back and switch households in Settings to use this folder.';
  });
  String? _summary;
  bool get _canSend =>
      widget.session.tokens.hasScope('core:write') &&
      widget.session.tokens.hasScope('files:write');
  bool _recheck = false;

  Future<bool> _intact(VerifiedDocument doc) async {
    final bytes = await _channel.invokeMethod<Uint8List>(
      'readSibling',
      _sibling(doc),
    );
    return bytes != null && digest(bytes) == doc.hash;
  }

  EditConsent? _consent;
  ReviewedEdit? _attempt;
  Future<EditOutcome>? _sending;

  void _review(VerifiedDocument doc) => unawaited(
    _run('Reading edit…', (_, run) async {
      if (!_stops.permits(_binding!)) return _paused;
      final local = await _read(doc);
      if (local == null || !_active(run) || digest(local.bytes) == doc.hash) {
        return 'The copy changed. Check again.';
      }
      if (_conflicts.containsKey(doc) &&
          (!await _intact(doc) || !_active(run))) {
        return 'The saved Files copy changed. Check both copies again.';
      }
      _consent = (
        scope: _live,
        destination: _binding!['source']!,
        review: (
          folder: _binding!['folder']!,
          document: doc,
          identity: local.identity,
          hash: digest(local.bytes),
        ),
      );
      return '';
    }),
  );

  Future<EditOutcome> _send(
    EditConsent approved,
    ValueChanged<int> progress,
  ) async {
    final run = _generation;
    if (!_active(run) || _consent != approved) return EditOutcome.retained;
    final doc = approved.review.document;
    final base = _base(doc.id);
    final source = _source(run);
    final attempt = _attempt = source.reviewedEdit(
      approved: approved,
      current: () => _active(run) && _stops.permits(_binding!) ? _live : null,
      base: base,
      store: DraftUploadStore(base),
      read: () async {
        if (_conflicts.containsKey(doc) &&
            (!await _intact(doc) || !_active(run))) {
          return null;
        }
        return _read(doc);
      },
      onProgress: progress,
    );
    try {
      await _stops.contact(_binding!, source);
      final result = await attempt.attempt(
        recovery: widget.documents,
        resolvingConflict: _conflicts.containsKey(doc),
      );
      if (_active(run) &&
          (result == EditOutcome.verified || result == EditOutcome.laterEdit)) {
        await attempt.commitTo(_journal());
        if (_active(run)) _recheck = true;
      }
      return result;
    } on Object {
      return EditOutcome.retained;
    }
  }

  void _closeReview() {
    _consent = null;
    // Another device can ask for a stop during a send.
    if (_recheck || !_stops.permits(_binding!)) {
      _recheck = false;
      unawaited(_receive());
      return;
    }
    unawaited(
      _run('Checking local edits…', (_, run) async {
        await _sending;
        if (_active(run)) await _inspect(_journal(), run);
        return '';
      }),
    );
  }

  @override
  void initState() {
    super.initState();
    _pages.add(this);
    _automatic[_journalKey]?._cancel();
  }

  @override
  void dispose() {
    _pages.remove(this);
    _attempt?.stop();
    _cancel();
    super.dispose();
  }

  bool _visible = false;
  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final visible = ModalRoute.isCurrentOf(context) == true;
    if (_visible == visible) return;
    _visible = visible;
    _cancel();
    _generation++;
    _attempt?.stop();
    _recheck = false;
    _conflicts.clear();
    _consent = null;
    _offer = null;
    _pending = [];
    if (!visible) return;
    _summary = null;
    _binding = null;
    _status = null;
    _choice = null;
    _choices = [];
    _endedFolder = null;
    _stopping = false;
    unawaited(
      _run('Looking for your offline folder…', (source, run) async {
        try {
          await _stops.resume(active: () => _active(run));
        } on FileSystemException {
          // Unreadable records block a check. Still show what is paired.
        }
        await _readUnreadable();
        if (!_active(run)) return '';
        final saved = await _stops.current();
        if (!_active(run)) return '';
        _show(saved);
        if (saved != null) {
          try {
            await _inspect(_journal(), run);
          } on Object {
            // A paused folder needs its Stop advice, not its history.
            if (!_active(run) || _stops.permits(saved)) rethrow;
          }
          await _stops.report(source, active: () => _active(run));
          return _stops.permits(saved)
              ? 'Check now for new and updated documents.'
              : _paused;
        }
        await _readEnded();
        if (!_active(run)) return '';
        await _stops.report(source, active: () => _active(run));
        return _active(run) ? _list(source) : '';
      }),
    );
  }

  Future<String> _list(DesktopFolder source) async {
    _choices = await source.folders();
    return _choices.isEmpty
        ? 'No available folders in Home.'
        : 'Choose a folder in Home.';
  }

  @override
  http.Client get _httpClient => widget.httpClient;
  @override
  Future<void> Function(AccountSession) get _failure =>
      widget.onAuthenticationFailure;

  /// Read once per change, never while building.
  PairingStatus? _status;
  void _readStatus() => _status = switch (_binding) {
    null => null,
    final binding => _stops.status(binding),
  };

  void _show(Map<String, String>? binding) => setState(() {
    _binding = binding;
    if (binding != null) _endedFolder = null;
    _readStatus();
  });

  String get _paused => [
    'Syncing is paused until this folder is stopped. Your files are safe.',
    if (_binding case final binding?) ?_reasons[_stops.held(binding)],
    'Choose Stop and keep files.',
  ].join(' ');

  /// Folders that keep unsent drafts Hub could not read.
  List<String> _unreadable = [];

  /// Before any report: a stalled server must not hide them.
  Future<void> _readUnreadable() async {
    try {
      final names = await _stops.unreadable();
      if (mounted) setState(() => _unreadable = names);
    } on Exception {
      // Documents is out of reach. Keep what is shown.
    }
  }

  /// The previous folder of a finished background stop, while none is paired.
  String? _endedFolder;

  Future<void> _readEnded() async {
    final run = _generation;
    try {
      final name = await _stops.ended();
      if (!_active(run) || _binding != null || !mounted) return;
      setState(() => _endedFolder = name);
    } on Object {
      if (!_active(run) || _binding != null || !mounted) return;
      setState(() => _endedFolder = null);
    }
  }

  Future<void> _run(
    String message,
    Future<String> Function(DesktopFolder, int) task,
  ) async {
    final run = ++_generation;
    setState(() {
      _busy = true;
      _offer = null;
      _message = message;
    });
    _cancel();
    _abort = Completer<void>();
    await _exclusive(() async {
      try {
        if (!_active(run)) return;
        final result = await task(_source(run), run);
        if (_active(run)) _message = result;
      } on Object catch (error) {
        if (_active(run)) {
          final refused =
              error is StubeProblem && [401, 403, 404].contains(error.status);
          _message = error is TransferBlocked && !_stops.permits(_binding!)
              ? _paused
              : error is TransferBlocked ||
                    refused && _binding?['controlled'] != null
              ? _unconfirmed
              : refused
              ? 'Access denied or folder unavailable. Your local files remain here.'
              : 'Could not finish. Check your connection and private folder. Local edits are safe.';
        }
      } finally {
        if (_currentRun(run)) {
          setState(() {
            if (!_active(run)) _message = 'Check paused. Your files are safe.';
            _busy = false;
            _stopping = false;
            _readStatus();
          });
        } else if (mounted && _replaced) {
          _showReplaced();
        }
      }
    });
  }

  /// Finish a recorded stop even when no folder is paired anymore.
  Future<void> _resume() => _binding != null
      ? _receive()
      : _run('Reporting the last stop…', (source, run) async {
          await _finishStops(source, run);
          return _choice == null && _active(run) ? _list(source) : '';
        });

  /// What the server listed, while the member decides on remote stop.
  List<ReportedPairing>? _offer;

  void _discover() => unawaited(
    _run('Checking your server…', (source, run) async {
      try {
        final others = await _stops.others(_binding!, source);
        if (_active(run)) _offer = others;
        return '';
      } on Object {
        return 'Stopping from another device is not available right now. '
            'Your server may need an update. This folder keeps syncing as before.';
      }
    }),
  );

  void _allow(MacLabel label) => unawaited(
    _run('Setting up remote stop…', (source, run) async {
      try {
        await _stops.enrollment.enroll(_binding!, label);
      } on Object {
        // The saved state below tells how far this got.
      }
      final saved = await _stops.current();
      if (!_active(run)) return '';
      if (saved == null) throw StateError('No folder');
      _show(saved);
      final (:pairing, :blocked) = _stops.status(saved);
      if (blocked) return _paused;
      return pairing == null
          ? 'Could not set up remote stop. This folder keeps syncing as before.'
          : _pass(source, run);
    }),
  );

  @override
  void _forget({bool explainEnded = true}) {
    _conflicts.clear();
    _pending = [];
    _summary = null;
    _choices = [];
    _endedFolder = null;
    _message = _ended;
    _show(null);
    unawaited(_readUnreadable());
    if (explainEnded) unawaited(_readEnded());
  }

  Future<void> _receive() => _run('Checking access…', _pass);

  Future<String> _pass(DesktopFolder source, int run) async {
    if (await _finishStops(source, run)) {
      return _stops.waiting ? _unshared : _ended;
    }
    if (!_active(run)) return '';
    if (_binding != null && !_stops.permits(_binding!)) return _paused;
    final folder = _binding?['folder'] ?? _choice!.id;
    final result = await _checkFolder(
      source,
      run,
      folder,
      create: _binding != null
          ? null
          : () async {
              final saved = await _channel.invokeMapMethod<String, String>(
                'create',
                {'scope': _scope, 'folder': folder, 'source': _choice!.name},
              );
              if (saved == null) throw StateError('No destination');
              if (_active(run)) {
                _choice = null;
                _show(saved);
              }
            },
      progress: (done, total) =>
          setState(() => _message = 'Checked $done of $total items.'),
    );
    if (result == null) return _stops.waiting ? _unshared : _ended;
    if (!_active(run)) return '';
    return '${result.verified} verified · ${result.skipped} skipped · ${result.different} different. '
        '${result.different > 0 ? "Local and server copies kept. " : ""}'
        '${result.reported ? "" : "Status could not be shared."}';
  }

  void _stop() {
    final binding = _binding;
    // A check can finish this stop just before the button disappears.
    if (binding == null) return;
    if (_replaced) return _showReplaced();
    _stopping = true;
    MacPairing? pairing;
    var recorded = true;
    try {
      // Before waiting for a running check, so closing Hub cannot lose it.
      pairing = _stops.begin(binding);
    } on Object {
      recorded = false;
    }
    unawaited(
      _run('Stopping…', (source, run) async {
        if (!recorded) {
          return 'Could not save the stop. The folder is still paired. Make sure this Mac has free space, restart it and try again.';
        }
        try {
          await _sending;
          await _stops.preserve(binding, pairing, active: () => _active(run));
        } on HeldStop catch (why) {
          return '${_reasons[why]} Then try Stop again. The folder is still paired and its files are safe.';
        } on Object {
          return 'Could not finish the stop. The folder is still paired and its files are safe. Try Stop again.';
        }
        await _readUnreadable();
        if (!_active(run)) return '';
        try {
          await _stops.detach(binding, pairing);
        } on Object {
          // The folder can be gone although recording that failed.
          if ((await _stops.current())?['name'] == binding['name']) rethrow;
        }
        if (!_active(run)) return '';
        _forget(explainEnded: pairing != null);
        // Local stop also works without access to the server. A damaged pairing
        // record leaves nothing to acknowledge.
        var shared = pairing != null || !binding.containsKey('pairing');
        try {
          if (pairing != null) await _stops.acknowledge(pairing, source);
        } on Object {
          shared = false;
        }
        try {
          shared = await _stops.disconnected(binding, source) && shared;
        } on Object {
          shared = false;
        }
        if (shared) return _message;
        return _unshared;
      }),
    );
  }

  @override
  Widget build(BuildContext context) {
    if (_consent case final consent?) {
      return MacEditPage(
        consent: consent,
        canSend: _canSend,
        showSibling: _conflicts.containsKey(consent.review.document)
            ? () => _channel.invokeMethod<void>(
                'showSibling',
                _sibling(consent.review.document),
              )
            : null,
        close: _closeReview,
        stop: () => _attempt?.stop(),
        send: (approved, progress) =>
            _sending = _exclusive(() => _send(approved, progress)),
      );
    }
    if (_offer case final others?) {
      return MacRemoteStopPage(
        folder: _binding!['source'] ?? '',
        others: others,
        allow: _allow,
        cancel: () => setState(() => _offer = null),
      );
    }
    return _folderPage(context);
  }

  /// How this folder can be stopped. A damaged pairing shows its advice in the
  /// message instead.
  Widget? _control(PairingStatus status) {
    if (status.pairing case final pairing?) {
      return StubeValueTile(
        title: '${pairing.label.title} · ${pairing.code}',
        value: pairing.stopRequested
            ? 'Stop requested. Syncing is paused.'
            : pairing.registration != null
            ? 'Your server has not confirmed this Mac yet. Syncing waits for it.'
            : 'Your other devices can ask this Mac to stop this folder.',
      );
    }
    if (status.blocked) return null;
    final allowed = widget.session.tokens.hasScope('files:write');
    return StubeValueTile(
      title: 'Stop from another device',
      value:
          'Not set up. This folder can only be stopped on this Mac.'
          '${allowed || widget.session.tokens.household == null ? '' : ' Sign in with upload access to change this.'}',
      onTap: _busy || !allowed ? null : _discover,
    );
  }

  Widget _folderPage(BuildContext context) => Scaffold(
    appBar: AppBar(title: const Text('Offline folder')),
    body: StubeActionPage(
      body: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: Theme.of(context).extension<StubeTokens>()!.space4,
        children: [
          if (_summary case final summary?) Text(summary),
          if (_binding?['source'] case final name?) Text('Home / $name'),
          if (_binding != null)
            Text("Hub Documents / ${_binding!['name']}")
          else if (_choice != null)
            Text('Home / ${_choice!.name}'),
          if (_binding != null || _choice != null)
            const Text(
              'Hub receives documents up to 16 MiB and updates unchanged copies. Subfolders are skipped. New files stay local. Only Send replaces a document in Files.',
            ),
          if (_choice != null)
            const Text(
              'Copies stay on this Mac even if you lose access to the folder. '
              'If you share or lose this Mac, someone else could read them.\n\n'
              'Create a new private folder in Hub’s Documents on this Mac?',
            ),
          if (!_busy && _binding?['source']?.isNotEmpty == true)
            for (final doc in [..._conflicts.keys, if (_canSend) ..._pending])
              StubeValueTile(
                title: doc.name,
                value: _conflicts.containsKey(doc)
                    ? 'Review both copies'
                    : 'Review edit',
                onTap: () => _review(doc),
              ),
          if (_binding?['recovery'] != null)
            StubeValueTile(
              title: 'Open recovery copies',
              value: 'Previous copies and edits saved during updates are in Hub’s Documents.',
              onTap: _busy
                  ? null
                  : () => unawaited(
                      _run('Opening recovery copies…', (_, _) async {
                        await _channel.invokeMethod<void>(
                          'openRecovery',
                          _args,
                        );
                        return 'Recovery copies shown in Finder.';
                      }),
                    ),
            ),
          for (final name in _unreadable)
            StubeValueTile(
              title: 'An unsent copy could not be read',
              value:
                  'Hub kept its data unchanged in Hub Documents / $name. Remove that folder when you no longer need it.',
            ),
          if (_binding == null)
            if (_endedFolder case final ended?)
              StubeValueTile(
                title: HubTexts.ofScreen(context).endedFolder,
                value: HubTexts.ofScreen(context).endedFolderValue(ended),
              ),
          if (_status case final status?) ?_control(status),
          if (_message.isNotEmpty)
            Semantics(liveRegion: true, child: Text(_message)),
          if (!_busy && _binding == null && _choice == null)
            for (final item in _choices)
              StubeValueTile(
                title: item.name,
                value: 'Home',
                onTap: () => setState(() {
                  _choice = item;
                  _message = '';
                }),
              ),
        ],
      ),
      actions: [
        if (!_busy && (_binding != null || _choice != null))
          FilledButton(
            onPressed: _receive,
            child: Text(_binding == null ? 'Create private copy' : 'Check now'),
          ),
        if (!_busy && _binding == null && _choice == null)
          TextButton(
            onPressed: () =>
                unawaited(_run('Checking Home…', (source, _) => _list(source))),
            child: const Text('Reload'),
          ),
        if (!_busy && _choice != null)
          TextButton(
            onPressed: () => setState(() => _choice = null),
            child: const Text('Cancel'),
          ),
        if (!_busy && _binding != null)
          TextButton(
            onPressed: () => unawaited(
              _run('Opening Finder…', (_, _) async {
                await _channel.invokeMethod<void>('open', _args);
                return 'Opened in Finder.';
              }),
            ),
            child: const Text('Open in Finder'),
          ),
        if (_binding != null && !_stopping)
          TextButton(
            onPressed: _stop,
            child: const Text('Stop and keep files'),
          ),
      ],
    ),
  );
}

const _channel = MethodChannel('dev.stube.general/offline');

/// Completed by the caller with what happens to the folder.
const _reasons = {
  HeldStop.unopenable: 'Hub cannot open the stored data of an unsent copy, so it cannot keep it. Restart this Mac first.',
  HeldStop.unsaved: 'Hub could not save an unsent copy in its Documents. Make sure this Mac has free space first.',
};

const _unconfirmed =
    'Your server did not confirm this Mac, so syncing is paused. Your files are safe. '
    'Check now to try again. If this continues, choose Stop and keep files, then create a new private copy.';
const _ended = 'Stopped. Files kept on this Mac.';
const _unshared =
    'Stopped. Files kept on this Mac. Status could not be shared.';

// One journal per account and household. The page owns it throughout review,
// including while another route covers it. Drain cancelled native work before
// letting a new owner open the journal.
final _pages = <_MacFolderState>{};
final _automatic = <String, MacReconnect>{};
final _draining = <String, Completer<void>>{};

mixin _MacReceive {
  Completer<void>? _abort;
  void _cancel() {
    final abort = _abort;
    if (abort != null && !abort.isCompleted) abort.complete();
  }

  Future<T> _exclusive<T>(Future<T> Function() task) async {
    final previous = _draining[_journalKey];
    final done = Completer<void>();
    _draining[_journalKey] = done;
    try {
      if (previous != null) await previous.future;
      return await task();
    } finally {
      if (_draining[_journalKey] == done) _draining.remove(_journalKey);
      done.complete();
    }
  }

  AccountSession get _session;
  String get _household;
  Directory get _storage;
  Future<Directory> Function() get _documents;
  http.Client get _httpClient;
  Future<void> Function(AccountSession) get _failure;
  bool _active(int run);

  /// Asks the server again before each file request of the paired folder.
  DesktopFolder _source(int run) {
    late final DesktopFolder source;
    return source = DesktopFolder.forSession(
      _session,
      httpClient: _httpClient,
      abortTrigger: _abort?.future,
      isCurrent: () => _active(run),
      onAuthenticationFailure: _failure,
      permit: () => _stops.permit(_binding, source),
    );
  }

  late final _stops = MacStop(
    storage: _storage,
    scope: _scope,
    documents: _documents,
  );
  void _describe(DateTime? checked, DraftCounts counts) {}

  late final _journalKey = '${_storage.absolute.path}/$_scope';
  late final _scope = _scopeOf(_session, _household);
  Map<String, String>? _binding;
  Map<String, Object?> get _args => {
    'scope': _scope,
    'folder': _binding?['folder'],
    'destination': _binding?['name'],
  };

  List<VerifiedDocument> _pending = [];
  final _conflicts = <VerifiedDocument, int>{};
  Map<String, Object?> _sibling(VerifiedDocument doc, [int? copy]) => {
    ..._args,
    'identity': _live.binding,
    'name': doc.name,
    'slot': digest(
      utf8.encode(
        jsonEncode([doc.id, doc.version, doc.hash, copy ?? _conflicts[doc]]),
      ),
    ),
  };

  EditScope get _live => (
    account: _session.record.accountKey,
    household: _household,
    binding: _binding!['identity']!,
  );
  Directory _base(String id) => MacStop.draft(_storage, _scope, _binding!, id);

  Future<LocalEdit?> _read(VerifiedDocument doc) => readMacSnapshot(
    scope: _scope,
    folder: _binding!['folder']!,
    destination: _binding!['name']!,
    directoryIdentity: _live.binding,
    name: doc.name,
  );

  MacJournal _journal() => MacJournal.open(
    _storage,
    _scope,
    _binding!['folder']!,
    _binding!['name']!,
    _binding!['identity']!,
  );
  Future<DraftCounts> _inspect(MacJournal journal, int run) async {
    final checked = journal.checked;
    if (checked == null && journal.entries.isEmpty && journal.review == 0) {
      return (pending: 0, review: 0);
    }
    final edits = <VerifiedDocument>[];
    final counts = await journal.inspect((name) {
      if (!_active(run)) throw StateError('Stopped');
      return _channel.invokeMethod<Uint8List>('inspect', {
        ..._args,
        'name': name,
      });
    }, onPending: edits.add);
    if (!_active(run)) throw StateError('Stopped');
    _pending = edits;
    _describe(checked, counts);
    return counts;
  }

  /// The paired folder is disconnected. Runs before any slow report.
  void _forget() {}

  /// Finish recorded stops. Returns whether that ended the paired folder.
  Future<bool> _finishStops(DesktopFolder source, int run) async {
    if (!await _stops.resume(active: () => _active(run))) return false;
    final gone = _binding != null && await _stops.current() == null;
    if (!_active(run)) return false;
    if (gone) _forget();
    await _stops.report(source, active: () => _active(run));
    return gone;
  }

  /// One pass over [folder]. Null when another device stopped it meanwhile, so
  /// every kind of check ends such a pass the same way.
  Future<CopyResult?> _checkFolder(
    DesktopFolder source,
    int run,
    String folder, {
    Future<void> Function()? create,
    required void Function(int, int) progress,
  }) async {
    try {
      return await _transfer(
        source,
        run,
        folder,
        create: create,
        progress: progress,
      );
    } on Object {
      if (_binding == null || _stops.permits(_binding!)) rethrow;
      if (await _finishStops(source, run)) return null;
      throw const TransferBlocked();
    }
  }

  Future<CopyResult> _transfer(
    DesktopFolder source,
    int run,
    String folder, {
    Future<void> Function()? create,
    required void Function(int, int) progress,
  }) async {
    if (_binding case final binding?) await _stops.contact(binding, source);
    _conflicts.clear();
    final conflicts = <VerifiedDocument, int>{};
    late MacJournal journal;
    // Every write of downloaded bytes on this Mac.
    Future<bool?> place(String method, Map<String, Object?> args) async {
      await source.permitted();
      return _channel.invokeMethod<bool>(method, args);
    }

    final result = await source.receive(
      folder,
      prepare: () async {
        if (create != null) {
          await create();
        } else {
          await _channel.invokeMethod<void>('verify', _args);
        }
        if (!_active(run)) throw StateError('Stopped');
        journal = _journal();
      },
      inspectLocal: () {
        journal.save();
        return _inspect(journal, run);
      },
      observed: (node, matched) async {
        final base = _base(node.id);
        if (base.existsSync()) {
          final draft = await OfflineDraft.restore(base);
          if (!_active(run)) return;
          if (draft != null && draft.confirmedBy(node)) {
            // The downloaded bytes match the staged copy even if the
            // editor has already moved on to the next revision.
            journal.record(node, true);
            await draft.finish();
            return;
          }
        }
        journal.record(node, matched);
      },
      install: (node, bytes) async {
        final data = Uint8List.fromList(bytes);
        final old = journal.previous(node);
        if (old != null &&
            !Directory('${_base(node.id).path}/pending').existsSync()) {
          final local = await _read(old);
          if (!_active(run)) return false;
          if (local != null && digest(local.bytes) == old.hash) {
            final updated = await place('update', {
              ..._args,
              'identity': _live.binding,
              'entry': local.identity,
              'name': node.name,
              'original': local.bytes,
              'bytes': data,
            });
            if (!_active(run)) return false;
            final current = await _channel.invokeMapMethod<String, String>(
              'current',
              _args,
            );
            if (!_active(run) || current?['identity'] != _live.binding) {
              return false;
            }
            _binding = current;
            return updated == true;
          }
        }
        final baseline = journal.entries
            .where((e) => e.id == node.id)
            .firstOrNull;
        if (baseline != null &&
            baseline.name == node.name &&
            (node.contentVersion ?? 0) > baseline.version &&
            node.blake3 != baseline.hash) {
          final local = await _read(baseline);
          if (!_active(run)) return false;
          if (local != null &&
              digest(local.bytes) != baseline.hash &&
              digest(local.bytes) != node.blake3) {
            final doc = (
              id: node.id,
              name: node.name,
              version: node.contentVersion!,
              hash: node.blake3!,
            );
            // A different file in a previously allocated slot may be an
            // edited recovery copy. Keep it and try the next private slot.
            for (var copy = 0; _active(run); copy++) {
              final saved = await place('saveSibling', {
                ..._sibling(doc, copy),
                'bytes': data,
              });
              if (saved == null || !_active(run)) return false;
              if (!saved) continue;
              final current = await _channel.invokeMapMethod<String, String>(
                'current',
                _args,
              );
              if (!_active(run) || current?['identity'] != _live.binding) {
                return false;
              }
              _binding = current;
              conflicts[doc] = copy;
              break;
            }
            return false;
          }
        }
        return await place('install', {
              ..._args,
              'name': node.name,
              'bytes': data,
            }) ??
            false;
      },
      progress: progress,
    );
    if (!_active(run)) throw StateError('Stopped');
    conflicts.removeWhere((doc, _) => _pending.any((e) => e.id == doc.id));
    _conflicts.addAll(conflicts);

    return result;
  }
}

/// One receive-only check shared by concurrent foreground and network signals.
/// A stopped coordinator cannot resume, even after switching back to this home.
final class MacReconnect with _MacReceive {
  /// A coordinator lives for a single active account and household.
  MacReconnect({
    required this._session,
    required this._household,
    required this._storage,
    this._documents = getApplicationDocumentsDirectory,
    required this._httpClient,
    required bool Function() isCurrent,
    required Future<void> Function(AccountSession) onAuthenticationFailure,
  }) : _current = isCurrent,
       _failure = onAuthenticationFailure;

  @override
  final AccountSession _session;
  @override
  final String _household;
  @override
  final Directory _storage;
  @override
  final Future<Directory> Function() _documents;
  final bool Function() _current;
  @override
  final http.Client _httpClient;
  @override
  final Future<void> Function(AccountSession) _failure;
  bool _stopped = false;

  @override
  bool _active(int run) =>
      !_stopped &&
      _abort?.isCompleted == false &&
      _current() &&
      _session.tokens.household == _household;

  /// Cancel queued work and prevent any further installation or report.
  void stop() {
    _stopped = true;
    _cancel();
  }

  /// No automatic pairing, upload, or retry on denial.
  Future<void> check() {
    if (_stopped || !_current() || _session.tokens.household != _household) {
      return Future.value();
    }
    final pages = _pages.where((page) => page._journalKey == _journalKey);
    if (pages.isNotEmpty) {
      for (final page in pages) {
        if (identical(page._session, _session) &&
            page._visible &&
            page._currentRun(page._generation) &&
            (page._binding != null || page._stops.waiting) &&
            page._consent == null &&
            page._offer == null &&
            !page._busy &&
            !page._stopping) {
          final pass = page._resume();
          _abort = page._abort;
          return pass;
        }
      }
      return Future.value();
    }
    if (_automatic.containsKey(_journalKey)) {
      return _draining[_journalKey]!.future;
    }
    _automatic[_journalKey] = this;
    _abort = Completer<void>();
    return _exclusive(() async {
      try {
        await Future<void>.microtask(_check);
      } finally {
        _automatic.remove(_journalKey);
      }
    });
  }

  Future<void> _check() async {
    if (!_active(0)) return;
    try {
      final source = _source(0);
      await _stops.resume(active: () => _active(0));
      if (!_active(0)) return;
      final saved = await _stops.current();
      await _stops.report(source, active: () => _active(0));
      if (!_active(0) || saved == null) return;
      _binding = saved;
      await _checkFolder(source, 0, saved['folder']!, progress: (_, _) {});
    } on Exception {
      // Preserve the last completed observation until another explicit signal.
    } on StateError {
      // Cancellation or a changed document stops this pass.
    }
  }
}
