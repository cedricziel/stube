import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';

/// Lists the bundled typeface on the licence page. An app calls it once when it starts.
void registerFontLicenses() {
  LicenseRegistry.addLicense(() async* {
    yield LicenseEntryWithLineBreaks(const [
      'Atkinson Hyperlegible',
    ], await rootBundle.loadString('packages/stube_ui/fonts/OFL.txt'));
  });
}
