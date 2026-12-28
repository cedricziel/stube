import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:stube_core/hashing.dart';
import 'package:test/test.dart';

/// The upstream vectors' input: byte `i` is `i % 251`.
Uint8List _input(int length) =>
    Uint8List.fromList([for (var i = 0; i < length; i++) i % 251]);

List<({int length, String hash})> _vectors() {
  final file = File('test/fixtures/blake3_test_vectors.json');
  final json = jsonDecode(file.readAsStringSync()) as Map<String, Object?>;
  return [
    for (final c in json['cases']! as List<Object?>)
      (
        length: (c! as Map<String, Object?>)['input_len']! as int,
        hash: (c as Map<String, Object?>)['hash']! as String,
      ),
  ];
}

String _hashInPieces(Uint8List input, int piece) {
  final hasher = Blake3Hasher();
  for (var offset = 0; offset < input.length; offset += piece) {
    final end = offset + piece < input.length ? offset + piece : input.length;
    hasher.update(Uint8List.sublistView(input, offset, end));
  }
  return hasher.finalizeHex();
}

void main() {
  group('official vectors', () {
    test('blake3_matches_official_vectors', () {
      final vectors = _vectors();
      expect(
        vectors.map((v) => v.length),
        containsAll([0, 1, 1023, 1024, 1025, 102400]),
      );
      for (final v in vectors) {
        final hasher = Blake3Hasher()..update(_input(v.length));
        expect(hasher.finalizeHex(), v.hash, reason: 'input_len ${v.length}');
      }
    });

    test('empty_input_has_the_published_digest', () {
      expect(
        Blake3Hasher().finalizeHex(),
        'af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262',
      );
    });
  });

  group('streaming', () {
    test('blake3_chunk_boundaries_do_not_change_the_hash', () {
      // Odd sizes, the 64-byte block and 1024-byte chunk edges, and one past them.
      const pieces = [1, 3, 7, 63, 64, 65, 1000, 1023, 1024, 1025, 4097];
      for (final v in _vectors()) {
        final input = _input(v.length);
        for (final piece in pieces) {
          expect(
            _hashInPieces(input, piece),
            v.hash,
            reason: 'input_len ${v.length} in pieces of $piece',
          );
        }
      }
    });

    test('zero_length_updates_and_views_with_an_offset_are_harmless', () {
      final v = _vectors().firstWhere((v) => v.length == 4097);
      final padded = Uint8List(4097 + 13)..setRange(5, 5 + 4097, _input(4097));
      final view = Uint8List.sublistView(padded, 5, 5 + 4097);
      final hasher = Blake3Hasher()
        ..update(Uint8List(0))
        ..update(Uint8List.sublistView(view, 0, 1))
        ..update(Uint8List(0))
        ..update(Uint8List.sublistView(view, 1));
      expect(hasher.finalizeHex(), v.hash);
    });

    test('finalizing_twice_or_updating_afterwards_is_refused', () {
      final hasher = Blake3Hasher()..update(_input(10));
      hasher.finalizeHex();
      expect(hasher.finalizeHex, throwsStateError);
      expect(() => hasher.update(_input(1)), throwsStateError);
    });
  });

  group('bounded memory', () {
    test('blake3_streams_a_1_gib_file_in_constant_memory', () {
      // A 1 GiB file as 64 KiB reads of one reused buffer. The expected digest comes
      // from the reference Rust `blake3` crate hashing the same bytes.
      const chunkLength = 64 * 1024;
      const chunks = 16384;
      final chunk = Uint8List.fromList([
        for (var i = 0; i < chunkLength; i++) i % 251,
      ]);
      final hasher = Blake3Hasher();
      final start = ProcessInfo.currentRss;
      var peak = start;
      for (var i = 0; i < chunks; i++) {
        hasher.update(chunk);
        if (i % 512 == 0) {
          final rss = ProcessInfo.currentRss;
          if (rss > peak) peak = rss;
        }
      }
      final digest = hasher.finalizeHex();
      expect(
        digest,
        '7e03c1f9d08252073c639730f11c673d8c512f769c0ffdbaae828f9de89371e1',
      );
      // Buffering the input would grow the process by 1 GiB. The rest is the VM's own
      // heap, and that of tests that run beside this one: up to 70 MiB in CI.
      expect(peak - start, lessThan(256 * 1024 * 1024));
    }, timeout: const Timeout(Duration(minutes: 3)));
  });
}
