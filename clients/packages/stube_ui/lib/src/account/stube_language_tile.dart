import 'package:material_ui/material_ui.dart';

import '../layout/stube_choice_sheet.dart';
import '../layout/stube_settings_tiles.dart';
import '../states/stube_toast.dart';
import '../stube_icon.dart';
import '../texts/stube_language.dart';
import '../texts/stube_language_host.dart';
import '../texts/stube_texts.dart';

/// The settings row that shows and changes the language of the account. The choice applies at
/// once here, and on the person's other devices when they next start Stube.
class StubeLanguageTile extends StatefulWidget {
  /// Creates the row.
  const StubeLanguageTile({this.icon, super.key});

  /// A leading icon name from the shared set, where the rows around it have one.
  final String? icon;

  @override
  State<StubeLanguageTile> createState() => _StubeLanguageTileState();
}

class _StubeLanguageTileState extends State<StubeLanguageTile> {
  bool _saving = false;

  Future<void> _choose() async {
    final says = StubeTexts.ofScreen(context);
    final host = StubeLanguageHost.maybeOf(context);
    final messenger = ScaffoldMessenger.of(context);
    final now = StubeLanguageScope.chosenOf(context);
    final picked =
        await showStubeChoiceSheet<StubeLanguage?, ({StubeLanguage? language})>(
          context: context,
          title: says.language,
          choices: const [null, ...StubeLanguage.values],
          labelOf: says.languageName,
          row: (context, language) => ListTile(
            title: Text(says.languageName(language)),
            subtitle: language == null
                ? Text(
                    says.deviceLanguageAdvice,
                    style: Theme.of(context).textTheme.bodySmall,
                  )
                : null,
            trailing: language == now
                ? StubeIcon('check', semanticLabel: says.currentLanguage)
                : null,
            selected: language == now,
            onTap: () => Navigator.of(context).pop((language: language)),
          ),
        );
    if (picked == null || picked.language == now || host == null || !mounted) {
      return;
    }
    setState(() => _saving = true);
    try {
      await host.choose(picked.language);
    } on Object {
      if (mounted) {
        showStubeToast(
          messenger,
          says.languageNotSaved,
          kind: StubeToastKind.error,
          says: says,
        );
      }
    } finally {
      if (mounted) setState(() => _saving = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final says = StubeTexts.ofScreen(context);
    return StubeValueTile(
      title: says.language,
      value: says.languageName(StubeLanguageScope.chosenOf(context)),
      icon: widget.icon,
      enabled: !_saving,
      onTap: _choose,
    );
  }
}
