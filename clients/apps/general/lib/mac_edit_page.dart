import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:stube_core/reviewed_edit.dart';
import 'package:stube_ui/stube_ui.dart';

/// One account-scoped review. The harness supplies a synthetic transfer only.
/// The sender must compare the approved review with the controller's fresh
/// review, including the folder ID, before accepting consent.
class MacEditPage extends StatefulWidget {
  /// Show a single reviewed document from the selected Home folder.
  const MacEditPage({
    required this.review,
    required this.destination,
    required this.send,
    required this.stop,
    required this.close,
    super.key,
  });

  /// Exact local identity, bytes and remote revision under review.
  final EditReview review;

  /// Display name of the verified direct child of Home.
  final String destination;

  /// Start one foreground attempt and report server-confirmed offsets.
  final Future<EditOutcome> Function(EditReview, ValueChanged<int>) send;

  /// Cancel the current attempt, keeping any uncertain draft.
  final VoidCallback stop;

  /// Dismiss without starting another attempt.
  final VoidCallback close;

  @override
  State<MacEditPage> createState() => _MacEditPageState();
}

class _MacEditPageState extends State<MacEditPage> {
  int _generation = 0;
  int _revision = 0;
  VoidCallback? _cancel;
  EditOutcome? _outcome;
  int _bytes = 0;

  void _invalidate() {
    _generation++;
    final cancel = _cancel;
    _cancel = null;
    cancel?.call();
  }

  @override
  void didUpdateWidget(MacEditPage oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.review != oldWidget.review ||
        widget.destination != oldWidget.destination) {
      _invalidate();
      _revision++;
      _bytes = 0;
      _outcome = null;
    }
  }

  @override
  void dispose() {
    _invalidate();
    super.dispose();
  }

  Future<void> _send() async {
    if (_cancel != null || _outcome != null) return;
    final attempt = ++_generation;
    setState(() => _cancel = widget.stop);
    var outcome = EditOutcome.retained;
    try {
      outcome = await widget.send(widget.review, (bytes) {
        if (attempt == _generation && _cancel != null) {
          setState(() => _bytes = bytes);
        }
      });
    } on Exception {
      // A missing reply cannot tell us whether the replacement committed.
    }
    if (attempt != _generation) return;
    setState(() {
      _cancel = null;
      _outcome = outcome;
    });
  }

  void _stop() {
    if (_cancel == null) return;
    _invalidate();
    setState(() => _outcome = EditOutcome.retained);
  }

  String get _message => switch (_outcome) {
    EditOutcome.verified => 'The copy in Files matches your Mac.',
    EditOutcome.laterEdit =>
      'Files received the reviewed copy. A newer edit remains on this Mac.',
    EditOutcome.review => 'Review both copies before sending again. Your local edit is still on this Mac.',
    EditOutcome.retained => 'Your edit stays on this Mac. Hub could not confirm whether Files received it. Check both copies before sending again.',
    null when _cancel == null => 'Sending replaces the copy in Files. People with access to this document can see your changes.',
    null when _bytes == 0 => 'Checking access and preparing your edit…',
    null when _bytes == 1 => 'Sending… 1 byte received by Files.',
    null => 'Sending… $_bytes bytes received by Files.',
  };

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Scaffold(
      body: StubeActionPage(
        key: ValueKey(_revision),
        body: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          spacing: theme.extension<StubeTokens>()!.space4,
          children: [
            Semantics(
              header: true,
              child: Text(
                widget.review.document.name,
                style: theme.textTheme.headlineSmall,
              ),
            ),
            Text(
              'Home / ${widget.destination}',
              style: theme.textTheme.titleMedium,
            ),
            Semantics(liveRegion: true, child: Text(_message)),
          ],
        ),
        actions: [
          if (_cancel != null)
            TextButton(
              autofocus: true,
              onPressed: _stop,
              child: const Text('Stop'),
            )
          else if (_outcome != null)
            TextButton(
              autofocus: true,
              onPressed: widget.close,
              child: const Text('Close'),
            )
          else ...[
            TextButton(
              autofocus: true,
              onPressed: widget.close,
              child: const Text('Cancel'),
            ),
            FilledButton(
              onPressed: () => unawaited(_send()),
              child: const Text('Send'),
            ),
          ],
        ],
      ),
    );
  }
}
