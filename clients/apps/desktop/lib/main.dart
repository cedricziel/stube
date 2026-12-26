import 'dart:async';
import 'dart:io';

import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'stube.dart';

/// The OS releases the journal witness when the Linux window exits.
Future<void> main() async {
  try {
    final (home, lock) = await lockHome();
    runApp(SyncApp(home, http.Client(), lock: lock));
  } catch (_) {
    runApp(
      MaterialApp(
        theme: StubeTheme.light(),
        darkTheme: StubeTheme.dark(),
        home: const Scaffold(
          body: Center(
            child: Text(
              'Close other Stube Files windows and check your home folder permissions.',
            ),
          ),
        ),
      ),
    );
  }
}

/// One in-memory Files session.
class SyncApp extends StatefulWidget {
  /// Use an exclusively locked local directory.
  const SyncApp(
    this.home,
    this.transport, {
    this.lock,
    this.login = signIn,
    super.key,
  });

  /// System browser PKCE flow shared with the terminal.
  final Future<Pair> Function(
    String,
    http.Client,
    Directory, {
    void Function(String)? progress,
  })
  login;

  /// Private journal directory.
  final Directory home;

  /// Transport owned by this window.
  final http.Client transport;

  /// Keep the witness alive for the lifetime of the window.
  final LockFile? lock;

  @override
  State<SyncApp> createState() => _SyncAppState();
}

enum _Prompt { disconnect, expand }

class _SyncAppState extends State<SyncApp> {
  final destination = TextEditingController();
  final address = TextEditingController();
  final results = <String>[];
  List<FilesNode> folders = [];
  FilesNode? selected;
  Pair? pair;
  Timer? timer;
  bool busy = false;
  bool stopped = false;
  _Prompt? prompt;
  (String, File)? review;
  String message = '';

  @override
  void dispose() {
    timer?.cancel();
    destination.dispose();
    address.dispose();
    widget.transport.close();
    super.dispose();
  }

  Future<void> connect() async {
    final session = await widget.login(
      address.text.trim(),
      widget.transport,
      widget.home,
      progress: (line) {
        if (mounted) setState(() => results.add(line));
      },
    );
    if (session.folder == null) {
      folders = (await choices(session.client))
          .where((node) => safeName(node.name))
          .toList();
      pair = session;
    } else {
      pair = session;
      await session.check();
    }
  }

  Future<void> run(Future<void> Function() work) async {
    if (busy) return;
    timer?.cancel();
    setState(() {
      busy = true;
      results.clear();
      message = '';
    });
    try {
      await work();
    } catch (error) {
      review = null;
      results.clear();
      final temporary =
          error is http.ClientException ||
          error is SocketException ||
          error is StubeProblem &&
              (error.status >= 500 || [408, 429].contains(error.status));
      if (selected != null && pair?.folder == null && error is StateError) {
        message = 'Choose a new folder name that is not already in use.';
      } else if (pair?.folder == null) {
        pair = null;
        selected = null;
        folders = [];
        message = 'Check the HTTPS address, connection and Files access. Sign in to the same household to resume.';
      } else if (temporary) {
        message = 'Offline or server busy. Edits may be pending. Retrying in 30 seconds.';
      } else {
        stopped = true;
        message = 'Stopped. Check access and local files. Copies remain on this computer.';
      }
    } finally {
      if (mounted) {
        setState(() => busy = false);
        if (!stopped &&
            pair?.folder != null &&
            prompt == null &&
            review == null) {
          timer = Timer(const Duration(seconds: 30), () => run(pair!.check));
        }
      }
    }
  }

  @override
  Widget build(BuildContext context) => MaterialApp(
    theme: StubeTheme.light(),
    darkTheme: StubeTheme.dark(),
    home: Scaffold(body: Builder(builder: page)),
  );

  Widget page(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final session = pair;
    final chosen = selected;
    final comparison = review;
    final paired = session?.folder != null;
    final checked = DateTime.tryParse(session?.lastCheck ?? '')?.toLocal();
    final dates = MaterialLocalizations.of(context);
    return StubeActionPage(
      body: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: tokens.space4,
        children: [
          Text(
            paired
                ? 'Folder sync'
                : session == null
                ? 'Connect to Files'
                : 'Choose a Home folder',
            style: Theme.of(context).textTheme.headlineSmall,
          ),
          if (message.isNotEmpty)
            Semantics(liveRegion: true, child: Text(message)),
          if (busy)
            StubeLoading(
              label: session == null ? 'Signing in' : 'Checking Files',
            ),
          if (session == null) ...[
            TextField(
              controller: address,
              onSubmitted: (_) => run(connect),
              enabled: !busy,
              decoration: const InputDecoration(
                labelText: 'HTTPS server address',
              ),
            ),
            const Text(
              'Sign in through your browser, then return here to choose a folder.',
            ),
          ] else if (paired) ...[
            SelectableText('On this computer\n${session.localPath}'),
            if (prompt == null)
              TextButton(
                onPressed: () async {
                  try {
                    await session.openLocal();
                  } catch (_) {
                    if (mounted && pair == session && !stopped) {
                      setState(
                        () => message =
                            'Could not open the folder. Check the path above.',
                      );
                    }
                  }
                },
                child: const Text('Open local folder'),
              ),
            if (prompt == _Prompt.expand)
              const Text(
                'Send eligible documents and subfolders already in this folder and any you add later. Receive new documents and folders from Files. Move private files out first. This continues until you disconnect.',
              )
            else if (prompt == _Prompt.disconnect)
              const Text(
                'Both copies stay. Queued drafts are saved in Unsent- folders under ~/.stube-linux and will no longer be sent.',
              )
            else if (comparison != null) ...[
              SelectableText('Files copy saved at\n${comparison.$2.path}'),
              Text(
                'Checks paused. Compare both drafts of ${comparison.$1}. Save your choice in the local folder before publishing. Publishing replaces the version in Files.',
              ),
            ] else ...[
              if (!stopped && message.isEmpty)
                const Text(
                  'Checks every 30 seconds while this window is open.',
                ),
              Text(
                checked == null
                    ? 'No complete check yet'
                    : 'Last verified ${dates.formatMediumDate(checked)} at ${dates.formatTimeOfDay(TimeOfDay.fromDateTime(checked))}',
              ),
              if (!busy && !stopped && message.isEmpty)
                for (final name in session.conflicts)
                  OutlinedButton(
                    onPressed: () => run(() async {
                      review = (name, await session.compare(name));
                    }),
                    child: Text('Save Files copy of $name'),
                  ),
              if (session.sendsAdditions)
                const Text(
                  'Two-way creation is on. Disconnect to stop sending new files.',
                )
              else if (!busy && !stopped && message.isEmpty)
                TextButton(
                  onPressed: () {
                    timer?.cancel();
                    setState(() => prompt = _Prompt.expand);
                  },
                  child: const Text('Include new files and subfolders'),
                ),
              for (final line in results) SelectableText(line),
            ],
          ] else if (chosen == null) ...[
            if (folders.isEmpty)
              const Text(
                'No eligible folders. Create a folder directly in Home.',
              ),
            for (final folder in folders)
              OutlinedButton(
                onPressed: () => setState(() {
                  destination.text = 'Stube - ${folder.name}';
                  selected = folder;
                }),
                child: Text(folder.name),
              ),
          ] else ...[
            Text(chosen.name, style: Theme.of(context).textTheme.titleLarge),
            TextField(
              controller: destination,
              enabled: !busy,
              decoration: InputDecoration(
                labelText: 'New local folder in ${widget.home.parent.path}',
              ),
            ),
            const Text(
              'Edits sync both ways. Copies remain after disconnect or loss of access.',
            ),
            const Text(
              'Only existing documents up to 16 MiB. New files, subfolders, external storage, hidden and ambiguous names are excluded.',
            ),
          ],
        ],
      ),
      actions: [
        if (session == null)
          FilledButton(
            onPressed: busy ? null : () => run(connect),
            child: const Text('Sign in'),
          )
        else if (prompt != null) ...[
          if (prompt == _Prompt.expand)
            FilledButton(
              onPressed: busy
                  ? null
                  : () => run(() async {
                      prompt = null;
                      session.includeAdditions();
                      await session.check();
                    }),
              child: const Text('Send and receive new files'),
            )
          else
            FilledButton(
              onPressed: busy
                  ? null
                  : () => run(() async {
                      Pair.disconnect(widget.home);
                      pair = null;
                      folders = [];
                      selected = null;
                      prompt = null;
                      stopped = false;
                    }),
              child: const Text('Keep copies and disconnect'),
            ),
          TextButton(
            onPressed: () {
              setState(() => prompt = null);
              if (!stopped) unawaited(run(session.check));
            },
            child: const Text('Cancel'),
          ),
        ] else if (paired && comparison != null) ...[
          FilledButton(
            onPressed: busy
                ? null
                : () => run(() async {
                    review = null;
                    try {
                      final result = await session.confirm(comparison.$1);
                      if (result != null) {
                        results.add(result);
                        return;
                      }
                    } on ReviewChanged {
                      results.add(
                        'Files changed again. Save another copy before publishing.',
                      );
                    }
                    await session.check();
                  }),
            child: const Text('Publish my local copy'),
          ),
          TextButton(
            onPressed: busy
                ? null
                : () {
                    review = null;
                    unawaited(run(session.check));
                  },
            child: const Text('Keep both and resume checks'),
          ),
        ] else if (paired) ...[
          if (!stopped)
            FilledButton(
              onPressed: busy ? null : () => run(session.check),
              child: const Text('Check now'),
            ),
          TextButton(
            onPressed: busy
                ? null
                : () {
                    timer?.cancel();
                    setState(() => prompt = _Prompt.disconnect);
                  },
            child: const Text('Disconnect'),
          ),
        ] else if (chosen != null) ...[
          FilledButton(
            onPressed: busy
                ? null
                : () => run(
                    () => session.start(chosen.id, localName: destination.text),
                  ),
            child: const Text('Pair folder'),
          ),
          TextButton(
            onPressed: busy ? null : () => setState(() => selected = null),
            child: const Text('Back'),
          ),
        ] else
          TextButton(
            onPressed: () => setState(() => pair = null),
            child: const Text('Change connection'),
          ),
      ],
    );
  }
}
