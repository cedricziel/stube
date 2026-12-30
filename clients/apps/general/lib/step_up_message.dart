import 'package:stube_core/stube_core.dart';

import 'texts/members_texts.dart';

/// What the pages that are not translated yet tell the person when a fresh sign-in for
/// [household] did not count.
String stepUpMessage(StepUpProblem problem, {required String household}) =>
    const EnglishMembersTexts().stepUp(problem, house: household);
