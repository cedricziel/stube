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
            for (final line in lines ?? const <ImportItemLine>[])
              _Line(key: ValueKey('import-item-${line.id}'), line: line),
          ],
        ),
      ),
    );
  }
}

class _Line extends StatelessWidget {
  const _Line({required this.line, super.key});

  final ImportItemLine line;

  @override
  Widget build(BuildContext context) {
    final r = line.reading;
    final detail = r.detail;
    return Semantics(
      container: true,
      child: ListTile(
        contentPadding: EdgeInsets.zero,
        title: Text(line.label),
        subtitle: Text(detail == null ? r.status : '${r.status} · $detail'),
      ),
    );
  }
}
