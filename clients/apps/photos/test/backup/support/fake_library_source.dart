import 'package:photos/backup/library_source.dart';

/// A library the test controls; counts how often content is opened.
final class FakeLibrarySource implements LibrarySource {
  FakeLibrarySource(
    this.library, {
    this.level = LibraryAccess.full,
    this.failure,
    this.accessFailure,
  });

  /// Newest first, as the contract requires.
  List<LibraryAsset> library;
  LibraryAccess level;
  Object? failure;
  Object? accessFailure;
  int opens = 0;
  int enumerations = 0;

  @override
  Future<LibraryAccess> access() async {
    final f = accessFailure;
    if (f != null) throw f;
    return level;
  }

  @override
  Stream<LibraryAsset> assets() async* {
    enumerations++;
    for (final asset in library) {
      final f = failure;
      if (f != null) throw f;
      yield asset;
    }
  }

  @override
  Stream<List<int>> open(String localId, String resource) {
    opens++;
    return const Stream.empty();
  }
}
