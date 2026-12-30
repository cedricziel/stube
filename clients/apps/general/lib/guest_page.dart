import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_file_dialog/flutter_file_dialog.dart';
import 'package:http/http.dart' as http;
import 'package:http/io_client.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'guest_request.dart';

/// A single document snapshot for review.
typedef GuestSelection = ({String name, List<int> bytes});

Future<String?> _paste() async =>
    (await Clipboard.getData(Clipboard.kTextPlain))?.text;

Future<GuestSelection?> _pick() async {
  final path = Platform.isMacOS
      ? await const MethodChannel('dev.stube.general/guest')
            .invokeMethod<String>('pick')
      : await FlutterFileDialog.pickFile(params: const OpenFileDialogParams());
  if (path == null) return null;
  final file = File(path);
  try {
    return (name: file.uri.pathSegments.last, bytes: await readGuestFile(file));
  } finally {
    // The iOS dialog imports a disposable copy. The Mac panel returns the original.
    if (Platform.isIOS) await file.delete();
  }
}

/// The content of `file`, at most what the server takes from a guest.
Future<Uint8List> readGuestFile(File file) async {
  const limit = 100 * 1024 * 1024;
  final length = await file.length();
  if (length > limit) throw GuestFailure.refused;
  // One buffer of the whole size, so that the file is never held twice.
  final bytes = Uint8List(length);
  var read = 0;
  await for (final chunk in file.openRead(0, length + 1)) {
    // It changed while it was read.
    if (read + chunk.length > length) throw FileSystemException();
    bytes.setRange(read, read += chunk.length, chunk);
  }
  if (read != length) throw FileSystemException();
  return bytes;
}

/// One guest visit, independent of Hub's registry, browser and member client.
class GuestPage extends StatefulWidget {
  /// Creates a signed-out request form.
  const GuestPage({
    super.key,
    this.paste = _paste,
    this.pick = _pick,
    this.client,
  });

  /// Explicit clipboard read.
  final Future<String?> Function() paste;

  /// Single document selected by the guest.
  final Future<GuestSelection?> Function() pick;

  /// Anonymous transport owned by this visit.
  final http.Client? client;

  @override
  State<GuestPage> createState() => _GuestPageState();
}

class _GuestPageState extends State<GuestPage> {
  late final _client = widget.client ?? IOClient();
  GuestRequest? _request;
  GuestGrant? _grant;
  String? _origin;
  String? _name;
  Future<void> Function()? _send;
  String? _error;
  bool _received = false;
  bool _busy = false;
  double _progress = 0;
  int _actionId = 0;

  @override
  void dispose() {
    _client.close();
    super.dispose();
  }

  Future<void> _advance(int displayedId) async {
    if (!mounted || _busy || displayedId != _actionId) return;
    // Consume this action before an async result can change the next prompt.
    _actionId++;
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      if (_send case final send?) {
        await send();
        _received = true;
        _send = null;
        _grant = null;
      } else if (_grant case final grant?) {
        final file = await widget.pick();
        if (file != null && mounted) {
          _name = file.name;
          _progress = 0;
          _send = grant.prepare(
            file.name,
            file.bytes,
            onProgress: (sent) {
              if (mounted) setState(() => _progress = sent);
            },
          );
        }
      } else if (_request case final request?) {
        _grant = await request.open(_client);
        _request = null;
      } else {
        _request = GuestRequest.parse((await widget.paste() ?? '').trim());
        _origin = _request?.origin;
        if (_request == null) _error = 'Copy an HTTPS file request link first.';
      }
    } on GuestFailure catch (failure) {
      switch (failure) {
        case GuestFailure.closed:
          _request = null;
          _grant = null;
          _send = null;
          _name = null;
          _origin = null;
          _error = 'Request unavailable. Check the link with the sender.';
        case GuestFailure.uncertain:
          _error = 'No receipt yet. Retry here to avoid sending a duplicate.';
        case GuestFailure.refused:
          _send = null;
          _name = null;
          _error = 'File not accepted. Choose a file up to 100 MB.';
      }
    } catch (_) {
      _error = 'Could not read the link or file. Try again.';
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final gap = SizedBox(height: theme.extension<StubeTokens>()!.space4);
    final displayedId = _actionId;
    final action = switch ((_send, _grant, _request)) {
      (Object(), _, _) => _error == null ? 'Send file' : 'Retry send',
      (_, _, Object()) => 'Confirm server',
      (_, Object(), _) => 'Choose file',
      _ => 'Paste request link',
    };
    return PopScope(
      canPop: !_busy || _send == null,
      child: Scaffold(
        body: StubeActionPage(
          body: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Semantics(
                header: true,
                liveRegion: true,
                child: Text(
                  _received ? 'File received' : 'Send a file as a guest',
                  style: theme.textTheme.titleLarge,
                ),
              ),
              gap,
              if (_origin == null)
                const Text(
                  'Copy the private link from the person requesting a file.',
                ),
              if (_request != null) ...[
                const Text(
                  'Check this server with the sender before sharing your link with it.',
                ),
                gap,
              ],
              if (_origin case final origin?)
                Text(origin, style: theme.textTheme.titleMedium),
              if (_grant case final grant?) ...[
                gap,
                Text('Folder ID\n${grant.folder}'),
                if (_name == null) ...[
                  gap,
                  const Text('Choose one file up to 100 MB.'),
                ],
              ],
              if (_name case final name?) ...[
                gap,
                Text(name, style: theme.textTheme.titleMedium),
              ],
              if (_busy && _send != null) ...[
                gap,
                LinearProgressIndicator(
                  value: _progress,
                  semanticsLabel: 'Sending file',
                ),
              ],
              if (_error case final error?) ...[
                gap,
                Semantics(
                  liveRegion: true,
                  child: StubeMessageBlock.error(message: error),
                ),
              ],
            ],
          ),
          actions: [
            if (!_received)
              FilledButton(
                key: ValueKey(displayedId),
                onPressed: _busy ? null : () => _advance(displayedId),
                child: Text(_busy ? 'Working…' : action),
              ),
            TextButton(
              onPressed: _busy && _send != null
                  ? null
                  : () => Navigator.pop(context),
              child: Text(_received ? 'Done' : 'Cancel'),
            ),
          ],
        ),
      ),
    );
  }
}
