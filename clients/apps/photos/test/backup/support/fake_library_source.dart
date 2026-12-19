import 'package:photos/backup/library_source.dart';

/// A library the test controls; counts how often content is opened.
final class FakeLibrarySource implements LibrarySource {
  FakeLibrarySource(
    this.library, {
    this.level = LibraryAccess.full,
    this.failure,
    this.failAfter = 0,
    this.accessFailure,
  });

  /// Newest first, as the contract requires.
  List<LibraryAsset> library;
  LibraryAccess level;
  Object? failure;

  /// How many assets are yielded before [failure] is thrown.
  int failAfter;
  Object? accessFailure;
  int opens = 0;
  int enumerations = 0;

  /// Assets the stream has yielded, over every enumeration.
  int yielded = 0;

  /// Called after each asset is yielded, with the count so far.
  void Function(int yielded)? onYield;

  @override
  Future<LibraryAccess> access() async {
    final f = accessFailure;
    if (f != null) throw f;
    return level;
  }

  @override
  Stream<LibraryAsset> assets() async* {
    enumerations++;
    var inThisOne = 0;
    for (final asset in library) {
      final f = failure;
      if (f != null && inThisOne >= failAfter) throw f;
      yield asset;
      inThisOne++;
      yielded++;
      onYield?.call(yielded);
    }
  }

  @override
  Stream<List<int>> open(String localId, String resource) {
    opens++;
    return const Stream.empty();
  }
}
