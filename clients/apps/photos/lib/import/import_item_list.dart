import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'foreground_import.dart';
import 'import_item_words.dart';

/// The files of one share, one line each (photos-share-import design A21, read-only): the file's
/// name, a status word and one sentence.
///
/// It reads the lines once when it opens and again when [changes] says the batch moved. Reads
/// never overlap: one in flight, and one more after it when something asked meanwhile, so a burst
/// of byte counts is one read, not many. A read that fails says so and offers to try again; the
/// lines it had stay.
class ImportItemList extends StatefulWidget {
  /// The list of [batchId], read from [items] and refreshed on [changes].
  const ImportItemList({
    required this.items,
    required this.changes,
    required this.batchId,
    super.key,
  });

  /// Where the lines come from.
  final ImportItemSource items;

  /// Every change of a batch's progress; the list follows those of [batchId].
  final Stream<ImportProgress> changes;

  /// The share the list is for.
  final String batchId;

  @override
  State<ImportItemList> createState() => _ImportItemListState();
}

class _ImportItemListState extends State<ImportItemList> {
  StreamSubscription<ImportProgress>? _sub;
  List<ImportItemLine>? _lines;
  bool _failed = false;
  bool _reading = false;
  bool _again = false;
  bool _busy = false;
  bool _actionFailed = false;
  bool _nothingChanged = false;

  /// Counts the shares this state has shown: a read that answers for an earlier one is dropped.
  int _shown = 0;

  @override
  void initState() {
    super.initState();
    _attach();
  }

  @override
  void didUpdateWidget(ImportItemList old) {
    super.didUpdateWidget(old);
    if (old.batchId != widget.batchId ||
        !identical(old.items, widget.items) ||
        old.changes != widget.changes) {
      _attach();
    }
  }

  void _attach() {
    _shown++;
    _lines = null;
    _failed = false;
    _reading = false;
    _again = false;
    _busy = false;
    _actionFailed = false;
    _nothingChanged = false;
    unawaited(_sub?.cancel());
    // Listen first, then read: a change between the two is never missed.
    _sub = widget.changes.listen((p) {
      if (p.batchId == widget.batchId) _ask();
    });
    _ask();
  }

  void _ask() {
    if (_reading) {
      _again = true;
      return;
    }
    _reading = true;
    unawaited(_read(_shown));
  }

  Future<void> _read(int shown) async {
    do {
      _again = false;
      try {
        final lines = await widget.items.items(widget.batchId);
        if (shown != _shown || !mounted) return;
        setState(() {
          _lines = lines;
          _failed = false;
        });
      } on Object {
        if (shown != _shown || !mounted) return;
        setState(() => _failed = true);
      }
    } while (_again && shown == _shown && mounted);
    if (shown == _shown) _reading = false;
  }

  // Runs one action of the source, one at a time; the error goes to the framework's reporter, never
  // to the screen, which only says it did not work. The list is read again either way.
  Future<void> _act(Future<Object?> Function() act) async {
    if (_busy) return;
    final shown = _shown;
    setState(() {
      _busy = true;
      _actionFailed = false;
      _nothingChanged = false;
    });
    var ok = true;
    var changed = true;
    try {
      // false and 0 are the source's "nothing was changed": the share moved on meanwhile.
      final result = await act();
      changed = result != false && result != 0;
    } on Object catch (error, stack) {
      ok = false;
      FlutterError.reportError(
        FlutterErrorDetails(
          exception: error,
          stack: stack,
          library: 'photos import item list',
        ),
      );
    }
    if (shown != _shown || !mounted) return;
    setState(() {
      _busy = false;
      _actionFailed = !ok;
      _nothingChanged = ok && !changed;
    });
    _ask();
  }

  Future<void> _discard(ImportItemLine line) async {
    final shown = _shown;
    final sure = await showDialog<bool>(
      context: context,
      builder: (dialog) => AlertDialog(
        title: const Text('Discard this file?'),
        content: Text(
          'The copy Stube Photos kept is deleted. The original stays where it is.'
          '${line.mayBeInFiles ? ' It may already be in your library.' : ''}',
        ),
        actions: <Widget>[
          TextButton(
            style: touchTarget(),
            onPressed: () => Navigator.of(dialog).pop(false),
            child: const Text('Cancel'),
          ),
          TextButton(
            style: touchTarget(),
            onPressed: () => Navigator.of(dialog).pop(true),
            child: const Text('Discard'),
          ),
        ],
      ),
    );
    // The list may be gone while the question was open (a sign-out, another share's list).
    if (!mounted || shown != _shown) return;
    if (sure ?? false) {
      await _act(() => widget.items.discardItem(widget.batchId, line.id));
    }
  }

  @override
  void dispose() {
    unawaited(_sub?.cancel());
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>();
    final lines = _lines;
    final theme = Theme.of(context);
    return Semantics(
      container: true,
      child: Padding(
        padding: EdgeInsets.symmetric(horizontal: tokens?.space4 ?? 0),
        child: Column(
          key: const ValueKey('import-items'),
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: <Widget>[
            if (lines == null && !_failed)
              Text('Reading the files', style: theme.textTheme.bodyMedium),
            if (_failed)
              Semantics(
                liveRegion: true,
                container: true,
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: <Widget>[
                    const StubeMessageBlock.error(
                      message: "Couldn't read the files.",
                    ),
                    TextButton(
                      key: const ValueKey('import-items-retry'),
                      style: touchTarget(),
                      onPressed: _ask,
                      child: const Text('Try again'),
                    ),
                  ],
                ),
              ),
            if (lines != null && lines.any((l) => l.reading.waits))
              Padding(
                padding: EdgeInsets.symmetric(vertical: tokens?.space2 ?? 0),
                child: Text(
                  'Continues by itself while Stube Photos is open.',
                  key: const ValueKey('import-items-note'),
                  style: theme.textTheme.bodyMedium,
                ),
              ),
            if (_actionFailed || _nothingChanged)
              Semantics(
                liveRegion: true,
                container: true,
                child: StubeMessageBlock.error(
                  message: _actionFailed
                      ? "Couldn't do that. Try again."
                      : 'Nothing changed. The share has moved on.',
                ),
              ),
            if (lines != null && lines.where((l) => l.canRetry).length > 1)
              Align(
                alignment: AlignmentDirectional.centerEnd,
                child: TextButton(
                  key: const ValueKey('import-items-retry-all'),
                  style: touchTarget(),
                  onPressed: _busy
                      ? null
                      : () => _act(() => widget.items.retryAll(widget.batchId)),
                  child: const Text('Retry all'),
                ),
              ),
            for (final line in lines ?? const <ImportItemLine>[])
              _Line(
                key: ValueKey('import-item-${line.id}'),
                line: line,
                busy: _busy,
                onRetry: () =>
                    _act(() => widget.items.retryItem(widget.batchId, line.id)),
                onDiscard: () => _discard(line),
              ),
          ],
        ),
      ),
    );
  }
}

class _Line extends StatelessWidget {
  const _Line({
    required this.line,
    required this.busy,
    required this.onRetry,
    required this.onDiscard,
    super.key,
  });

  final ImportItemLine line;
  final bool busy;
  final VoidCallback onRetry;
  final VoidCallback onDiscard;

  @override
  Widget build(BuildContext context) {
    final r = line.reading;
    final detail = r.detail;
    return Semantics(
      container: true,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          ListTile(
            contentPadding: EdgeInsets.zero,
            title: Text(line.label),
            subtitle: Text(detail == null ? r.status : '${r.status} · $detail'),
          ),
          if (line.canRetry || line.canDiscard)
            Wrap(
              alignment: WrapAlignment.end,
              children: <Widget>[
                if (line.canRetry)
                  TextButton(
                    key: ValueKey('import-item-retry-${line.id}'),
                    style: touchTarget(),
                    onPressed: busy ? null : onRetry,
                    child: Semantics(
                      label: 'Retry ${line.label}',
                      excludeSemantics: true,
                      child: const Text('Retry'),
                    ),
                  ),
                if (line.canDiscard)
                  TextButton(
                    key: ValueKey('import-item-discard-${line.id}'),
                    style: touchTarget(),
                    onPressed: busy ? null : onDiscard,
                    child: Semantics(
                      label: 'Discard ${line.label}',
                      excludeSemantics: true,
                      child: const Text('Discard'),
                    ),
                  ),
              ],
            ),
        ],
      ),
    );
  }
}
