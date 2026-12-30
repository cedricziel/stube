import 'package:flutter_test/flutter_test.dart';
import 'package:photos/account_labels.dart';
import 'package:photos/texts/de.dart';
import 'package:photos/texts/en.dart';

/// Sentences and account labels spell an address without `https://`.
void main() {
  final old = Uri.parse('https://old.example.org');
  final plain = Uri.parse('http://new.example.org');

  for (final says in const [
    EnglishPhotosTexts(),
    GermanPhotosTexts(),
    FormalGermanPhotosTexts(),
  ]) {
    test('${says.runtimeType}', () {
      final sentences = [
        says.unreachable(old),
        says.notStube(old),
        says.setupWrong(old),
        says.insecure(old),
        says.notSaved(old),
        says.unchecked(old),
        says.insecureClaim(old),
        says.keep(old),
        says.kept(old),
        says.moved(old, plain),
        says.accountStays(old, plain),
        says.switchFailed(old, plain),
        says.movedNotStube(plain),
        says.movedSetupWrong(plain),
        says.followed(old, plain),
        says.addedStillMoving(old, 'https://old.example.org'),
      ];
      for (final sentence in sentences) {
        expect(sentence, isNot(contains('https://')));
      }
      expect(says.moved(old, plain), contains('http://new.example.org'));
    });
  }

  test('an account label', () {
    final labels = buildAccountLabels([
      (name: 'Alex', email: '', origin: 'https://home.example.org'),
      (name: 'Alex', email: '', origin: 'http://home.example.org'),
    ], compose: const EnglishPhotosTexts().accountOn);

    expect(
      [for (final label in labels) label.label],
      ['Alex on home.example.org', 'Alex on http://home.example.org'],
    );
  });
}
