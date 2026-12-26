import 'dart:async';
import 'dart:convert';

import 'package:flutter/services.dart';
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/desktop_folder.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

/// One private offline copy per account and household on this Mac.
class MacFolderPage extends StatefulWidget {
  /// Open the folder for the current household.
  const MacFolderPage({
    required this.session,
    required this.household,
    required this.httpClient,
    required this.isCurrent,
    required this.onAuthenticationFailure,
    super.key,
  });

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

class _MacFolderState extends State<MacFolderPage> {
  static const _channel = MethodChannel('dev.stube.general/offline');
  late final _scope = digest(
    utf8.encode(
      jsonEncode([widget.session.record.accountKey, widget.household]),
    ),
  );
  Map<String, String>? _binding;
  List<FilesNode> _choices = [];
  FilesNode? _choice;
  int _generation = 0;
  bool _busy = false, _stopping = false;
  String _message = '';
  bool _active(int run) =>
      mounted &&
      run == _generation &&
      widget.isCurrent() &&
      widget.session.tokens.household == widget.household;
  Map<String, Object?> get _args => {
    'scope': _scope,
    'folder': _binding?['folder'],
    'destination': _binding?['name'],
  };

  bool _visible = false;
  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final visible = ModalRoute.isCurrentOf(context) == true;
    if (_visible == visible) return;
    _visible = visible;
    _generation++;
    if (!visible) return;
    _binding = null;
    _choice = null;
    _choices = [];
    _stopping = false;
    unawaited(
      _run('Looking for your offline folder…', (source, run) async {
        final saved = await _channel.invokeMapMethod<String, String>(
          'current',
          _args,
        );
        if (!_active(run)) return '';
        _binding = saved;
        if (saved != null) return 'Check now to receive missing documents.';
        return _list(source);
      }),
    );
  }

  Future<String> _list(DesktopFolder source) async {
    _choices = await source.folders();
    return _choices.isEmpty
        ? 'No available folders in Home.'
        : 'Choose a folder in Home.';
  }

  Future<void> _run(
    String message,
    Future<String> Function(DesktopFolder, int) task,
  ) async {
    final run = ++_generation;
    setState(() {
      _busy = true;
      _message = message;
    });
    final source = DesktopFolder.forSession(
      widget.session,
      httpClient: widget.httpClient,
      isCurrent: () => _active(run),
      onAuthenticationFailure: widget.onAuthenticationFailure,
    );
    try {
      final result = await task(source, run);
      if (_active(run)) _message = result;
    } on Object catch (error) {
      if (_active(run)) {
        _message =
            error is StubeProblem && [401, 403, 404].contains(error.status)
            ? 'Access denied or folder unavailable. Your local files remain here.'
            : 'Could not finish. Check your connection and private folder. Local edits are safe.';
      }
    } finally {
      if (_active(run)) {
        setState(() {
          _busy = false;
          _stopping = false;
        });
      }
    }
  }

  void _receive() => unawaited(
    _run('Checking access…', (source, run) async {
      final folder = _binding?['folder'] ?? _choice!.id;
      final result = await source.receive(
        folder,
        prepare: () async {
          if (_binding == null) {
            final saved = await _channel.invokeMapMethod<String, String>(
              'create',
              {'scope': _scope, 'folder': folder, 'source': _choice!.name},
            );
            if (saved == null) throw StateError('No destination');
            if (_active(run)) {
              setState(() {
                _binding = saved;
                _choice = null;
              });
            }
          } else {
            await _channel.invokeMethod<void>('verify', _args);
          }
        },
        install: (name, bytes) async =>
            await _channel.invokeMethod<bool>('install', {
              ..._args,
              'name': name,
              'bytes': Uint8List.fromList(bytes),
            }) ??
            false,
        progress: (done, total) =>
            setState(() => _message = 'Checked $done of $total items.'),
      );
      return '${result.verified} verified · ${result.skipped} skipped · ${result.different} different. '
          '${result.different > 0 ? "Local and server copies kept. " : ""}'
          '${result.reported ? "" : "Status could not be shared."}';
    }),
  );

  void _stop() {
    _stopping = true;
    unawaited(
      _run('Stopping…', (source, run) async {
        final folder = _binding!['folder']!;
        await _channel.invokeMethod<bool>('stop', _args);
        if (!_active(run)) return '';
        setState(() {
          _binding = null;
          _choices = [];
          _message = 'Stopped. Files kept on this Mac.';
        });
        try {
          if (await source.disconnected(folder)) return _message;
        } on Object {
          // Local stop also works without access to the server.
        }
        return 'Stopped. Files kept on this Mac. Status could not be shared.';
      }),
    );
  }

  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: AppBar(title: const Text('Offline folder')),
    body: StubeActionPage(
      body: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: Theme.of(context).extension<StubeTokens>()!.space4,
        children: [
          if (_binding?['source'] case final name?) Text('Home / $name'),
          if (_binding != null)
            Text("Hub Documents / ${_binding!['name']}")
          else if (_choice != null)
            Text('Home / ${_choice!.name}'),
          if (_binding != null || _choice != null)
            const Text(
              'Hub receives missing documents up to 16 MiB directly in this folder. Subfolders are skipped. Local edits stay on this Mac and are never uploaded or replaced.',
            ),
          if (_choice != null)
            const Text(
              'Copies stay on this Mac even if you lose access to the folder. '
              'If you share or lose this Mac, someone else could read them.\n\n'
              'Create a new private folder in Hub’s Documents on this Mac?',
            ),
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
