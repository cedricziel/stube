import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'texts/hub_texts.dart';

/// The line under the title of an event or a contact in the language of [context]: its day, what
/// a person wrote and where it is kept. English is the server's own line. So is the line of a
/// server that doesn't send the parts, or that sends one this app doesn't know.
String? searchLine(BuildContext context, SearchItem item, DateTime now) {
  final line = item.line;
  if (line == null || StubeLanguageScope.of(context) == StubeLanguage.english) {
    return item.subtitle;
  }
  final says = HubTexts.of(context);
  final day = switch (line.day) {
    null => null,
    final day => DateTime.tryParse(day),
  };
  final place = switch (line.place) {
    'private' => says.privatePlace,
    'household' => says.household,
    'named' => line.placeName,
    _ => null,
  };
  if (place == null || (day == null && line.day != null)) return item.subtitle;
  String? when;
  if (day != null) {
    final date = MaterialLocalizations.of(context).formatMediumDate(day);
    when = [
      day.year == now.year ? date : says.dateIn(date, day.year),
      if (line.time case final time?) [time, ?line.zone].join(' '),
    ].join(', ');
  }
  return [?when, ?line.about, if (place.isNotEmpty) place].join(' · ');
}
