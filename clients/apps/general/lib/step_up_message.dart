import 'package:stube_core/stube_core.dart';

/// What to tell the person when a fresh sign-in for [household] did not count.
String stepUpMessage(StepUpProblem problem, {required String household}) =>
    switch (problem) {
      StepUpProblem.cancelled => 'You did not finish signing in.',
      StepUpProblem.denied =>
        'This sign-in was not approved. Use your own account for $household.',
      StepUpProblem.otherAccount =>
        'Someone else signed in, so that sign-in was not used. You are '
            'still signed in with your own account.',
      StepUpProblem.otherHousehold =>
        'That sign-in was for another household, so it was not used.',
      StepUpProblem.abandoned => 'Your household or sign-in changed.',
      StepUpProblem.failed =>
        'Signing in again did not work. Check your connection and try again.',
    };
