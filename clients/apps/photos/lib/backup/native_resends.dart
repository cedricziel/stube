import 'dart:convert';
import 'dart:io';

/// What is remembered of a chunk that was sent again for a refused token: the [attempt] it went
/// out as, how many of its sends were [refused], and until when that attempt's token was good.
typedef NativeResend = ({int attempt, int refused, DateTime? until});

/// The chunks a scheduled run resent with a freshly refreshed token, by chunk id. An answer to
/// such a send arrives in a later wake of the app, often a new process, so it is kept in a file.
/// Ids only: nothing of the item or the account.
final class NativeResends {
  /// Kept in [file]; with none, only as long as the object lives.
  NativeResends([this.file]);

  /// Where it is kept.
  final File? file;

  /// More than the system takes chunks of at once; older entries are of chunks long gone.
  static const _kept = 100;

  // One read, and one write after the other: two transfers may ask at once.
  Future<Map<String, NativeResend>>? _entries;
  var _written = Future<void>.value();

  /// What is remembered of the chunk [id].
  Future<NativeResend?> of(String id) async => (await _load())[id];

  /// Remembers [resend] of the chunk [id].
  Future<void> save(String id, NativeResend resend) async {
    final entries = await _load();
    entries
      ..remove(id)
      ..[id] = resend;
    while (entries.length > _kept) {
      entries.remove(entries.keys.first);
    }
    final text = jsonEncode({
      for (final MapEntry(:key, :value) in entries.entries)
        key: [
          value.attempt,
          value.refused,
          value.until?.millisecondsSinceEpoch,
        ],
    });
    await (_written = _written.then((_) async {
      await file?.writeAsString(text, flush: true);
    }));
  }

  /// Forgets everything.
  Future<void> clear() async {
    _entries = Future.value({});
    await (_written = _written.then((_) async {
      final kept = file;
      if (kept != null && kept.existsSync()) await kept.delete();
    }));
  }

  Future<Map<String, NativeResend>> _load() => _entries ??= _read();

  // A file that cannot be read is forgotten: the next refused send is resent once more.
  Future<Map<String, NativeResend>> _read() async {
    try {
      final json = jsonDecode(await file!.readAsString()) as Map;
      return {
        for (final MapEntry(:key, :value) in json.entries)
          key as String: (
            attempt: (value as List)[0] as int,
            refused: value[1] as int,
            until: value[2] == null
                ? null
                : DateTime.fromMillisecondsSinceEpoch(value[2] as int),
          ),
      };
    } on Object {
      return {};
    }
  }
}
