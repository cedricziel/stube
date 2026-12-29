import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'import_composition.dart' show ImportSessionStamp;
import 'import_progress_row.dart';
import 'import_queue.dart' show ImportAccountClosing;

/// What the import queue screen needs of one live binding (photos-share-import task
/// 4.4): the batches of one server, account, household and session generation, and
/// that binding's engine.
///
/// A host makes ONE source per live [stamp], once, and keeps it for as long as the
/// binding lives; the screen tells bindings apart by that object (identity), never by
/// the account id alone, so a household switch, a new token generation or a changed
/// ACL epoch is another binding even for the same account. A source never answers for
/// another binding.
abstract interface class ImportQueueSource {
  /// The server, account, household, token generation and ACL epoch this source
  /// answers for.
  ImportSessionStamp get stamp;

  /// The binding's batch ids now, in the order they are shown, or null until the
  /// first read.
  List<String>? get batches;

  /// Every later list of batch ids. An error means the list could not be read.
  Stream<List<String>> get changes;

  /// Reads the list again, once: the list, or a throw when it cannot be read.
  Future<List<String>> reload();

  /// The engine of this binding's batches, for the progress, cancel and cleanup of
  /// each row.
  ImportRowSource get rows;
}

/// The key of one row: its binding and its batch id. A batch id that a new binding
/// reuses is another row, with none of the old one's state.
final class ImportQueueRowKey extends LocalKey {
  /// The row of [batchId] under [binding].
  const ImportQueueRowKey(this.binding, this.batchId);

  /// The [ImportQueueSource] the row belongs to.
  final Object binding;

  /// The batch's id.
  final String batchId;

  @override
  bool operator ==(Object other) =>
      other is ImportQueueRowKey &&
      identical(other.binding, binding) &&
      other.batchId == batchId;

  @override
  int get hashCode => Object.hash(identityHashCode(binding), batchId);
}

/// The Photos import queue: the batches of the signed-in binding, each as the shared
/// [ImportProgressRow]. It owns no queue, engine or route; the caller decides where it
/// appears and which binding it shows.
///
/// What it cannot read it does not call empty: before the first read it says it is
/// reading, after a failed one it says so and offers to try again, and the rows it knew
/// stay, marked as possibly out of date.
class ImportQueueScreen extends StatefulWidget {
  /// Creates the screen for [source], or for no account when it is null.
  const ImportQueueScreen({required this.source, super.key});

  /// The signed-in binding's queue, or null when nobody is signed in.
  final ImportQueueSource? source;

  @override
  State<ImportQueueScreen> createState() => _ImportQueueScreenState();
}

class _ImportQueueScreenState extends State<ImportQueueScreen> {
  StreamSubscription<List<String>>? _sub;
  List<String>? _batches;
  bool _failed = false;
  bool _reloading = false;

  /// Counts the sources this state has shown: what an earlier one still says, or
  /// answers late, is dropped.
  int _shown = 0;

  /// Counts the answers of the source's `changes` stream, a list or a failure: a
  /// reload that began before one is older than it and does not overwrite it.
  int _answers = 0;

  @override
  void initState() {
    super.initState();
    _attach();
  }

  @override
  void didUpdateWidget(ImportQueueScreen old) {
    super.didUpdateWidget(old);
    if (!identical(old.source, widget.source)) _attach();
  }

  void _attach() {
    final shown = ++_shown;
    unawaited(_sub?.cancel());
    _sub = null;
    _failed = false;
    _reloading = false;
    final source = widget.source;
    if (source == null) {
      _batches = null;
      return;
    }
    // Listen first, then read: a change between the two is never missed.
    _sub = source.changes.listen(
      (batches) {
        if (shown == _shown && mounted) {
          setState(() {
            _answers++;
            _batches = _once(batches);
            _failed = false;
          });
        }
      },
      onError: (Object error) {
        if (shown == _shown && mounted) {
          setState(() {
            _answers++;
            _failed = true;
            // The binding is over: nothing of it stays on the screen.
            if (error is ImportAccountClosing) _batches = null;
          });
        }
      },
    );
    final now = source.batches;
    _batches = now == null ? null : _once(now);
  }

  static List<String> _once(List<String> ids) => <String>{...ids}.toList();

  Future<void> _retry() async {
    final source = widget.source;
    if (source == null || _reloading) return;
    final shown = _shown;
    final answers = _answers;
    setState(() => _reloading = true);
    List<String>? read;
    var over = false;
    try {
      read = await source.reload();
    } on ImportAccountClosing {
      over = true;
    } on Object {
      read = null;
    }
    if (shown != _shown || !mounted) return;
    setState(() {
      _reloading = false;
      // The source answered on its own while this read was out: that is newer.
      if (answers != _answers) return;
      if (read == null) {
        _failed = true;
        if (over) _batches = null;
      } else {
        _batches = _once(read);
        _failed = false;
      }
    });
  }

  @override
  void dispose() {
    unawaited(_sub?.cancel());
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: AppBar(
      title: Semantics(header: true, child: const Text('Shared photos')),
    ),
    body: SafeArea(child: _body(context)),
  );

  Widget _retryButton() => TextButton(
    key: const ValueKey('import-queue-retry'),
    style: touchTarget(),
    onPressed: _reloading ? null : _retry,
    child: Text(_reloading ? 'Trying again' : 'Try again'),
  );

  Widget _body(BuildContext context) {
    final source = widget.source;
    if (source == null) {
      return const StubeEmptyState(
        title: 'No account is open',
        description: 'Sign in to see what is importing.',
      );
    }
    final tokens = Theme.of(context).extension<StubeTokens>();
    final batches = _batches;
    if (batches == null && !_failed) {
      return const StubeLoading(label: 'Reading your shared photos');
    }
    if (batches == null || (_failed && batches.isEmpty)) {
      return Semantics(
        liveRegion: true,
        container: true,
        child: StubeEmptyState(
          title: "Couldn't read your shared photos",
          icon: 'warning',
          description: 'What is importing is not known right now.',
          action: _retryButton(),
        ),
      );
    }
    if (batches.isEmpty) {
      return const StubeEmptyState(
        title: 'No imports',
        description:
            'Photos and videos you share to Stube are listed here while '
            'they import.',
      );
    }
    return Center(
      child: ConstrainedBox(
        constraints: BoxConstraints(
          maxWidth: tokens?.breakpointCompact ?? double.infinity,
        ),
        child: ListView(
          padding: EdgeInsets.symmetric(vertical: tokens?.space2 ?? 0),
          children: <Widget>[
            if (_failed)
              Semantics(
                liveRegion: true,
                container: true,
                child: Padding(
                  padding: EdgeInsets.all(tokens?.space4 ?? 0),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: <Widget>[
                      const StubeMessageBlock.error(
                        message:
                            "Couldn't update your shared photos. What you see may "
                            'be out of date.',
                      ),
                      _retryButton(),
                    ],
                  ),
                ),
              ),
            for (final id in batches)
              ImportProgressRow(
                key: ImportQueueRowKey(source, id),
                source: source.rows,
                batchId: id,
              ),
          ],
        ),
      ),
    );
  }
}
