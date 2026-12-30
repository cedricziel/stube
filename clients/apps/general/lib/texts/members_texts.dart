import 'package:stube_core/stube_core.dart' show StepUpProblem;

/// The words of the page "Household members" in one language. `house` is the household's name
/// and `name` a member's; `self` is whether that member is the person.
abstract class MembersTexts {
  /// For the languages.
  const MembersTexts();

  /// The page's title.
  String get title;

  /// While the page loads.
  String get loading;

  /// The members could not be read.
  String get notLoaded;

  /// The person may not see the members.
  String get deniedHousehold;

  /// The person may not do that.
  String get deniedRole;

  /// What the roles are about.
  String get rolesAdvice;

  /// The button that reads the page again.
  String get reload;

  /// The button that leaves a question unanswered.
  String get cancel;

  /// The button that closes the link that was shown.
  String get done;

  /// What a [role] is called.
  String role(String role);

  /// The same beside a member's name, where it says what the role is about; [self] marks the
  /// person.
  String memberRole(String role, {required bool self});

  /// The only owner cannot leave.
  String onlyOwner(String house);

  /// The member is gone from [house].
  String gone(String name, String house, {required bool self});

  /// The role changed, so nothing was removed.
  String roleChanged(String name, {required bool self});

  /// The member was removed, or the person left.
  String removed(String name, String house, {required bool self});

  /// Nobody confirmed the removal.
  String removalUnconfirmed(String name, {required bool self});

  /// The button to the question, for a screen reader too with a [name].
  String remove([String? name]);

  /// The question before a removal.
  String removeQuestion(String name, String house, {required bool self});

  /// What a removal does.
  String removeEffect(String name, String house, {required bool self});

  /// While it runs.
  String removing({required bool self});

  /// The button that does it, or tries [again].
  String confirmRemoval({required bool self, required bool again});

  /// The role changed, so nobody was signed out.
  String signOutNotSent(String name);

  /// The member was signed out everywhere.
  String signedOut(String name, String house);

  /// Added when an earlier, unanswered request may have worked.
  String mayBeSignedOut(String name);

  /// Added when it is not known whether an earlier request worked.
  String mayBeSignedIn(String name);

  /// Added when nothing happened.
  String notSignedOut(String name);

  /// The server does not know the member.
  String get memberNotFound;

  /// The server wants a newer sign-in still.
  String get stillAsksForSignIn;

  /// The server did not answer.
  String get notConfirmed;

  /// The button to the question, for a screen reader too with a [name].
  String signOut([String? name]);

  /// The question before signing a member out.
  String signOutQuestion(String name);

  /// What signing out does.
  String signOutEffect(String name, String house);

  /// Whether app passwords and tokens end too.
  String revokeToo(String house);

  /// What happens to them otherwise.
  String get otherwiseKept;

  /// While the person signs in again.
  String get waitingForSignIn;

  /// While the member is signed out.
  String get signingOut;

  /// The button that does it, or tries [again].
  String confirmSignOut({required bool again});

  /// Why a fresh sign-in for [house] did not count.
  /// Without a [house] it is the one in use.
  String stepUp(StepUpProblem problem, {String? house});

  /// The heading of the open invitations.
  String get invitations;

  /// They could not be read.
  String get invitationsNotLoaded;

  /// There are none.
  String get noInvitations;

  /// Until when an invitation can be used, and how often it was.
  String invitationState(String expires, {required int uses, required int of});

  /// The button to the question before an invitation ends.
  String get revoke;

  /// The same for a screen reader.
  String revokeOne(String role, String expires);

  /// That question. [role] is the role's identifier.
  String revokeQuestion(String role, String expires);

  /// While it ends.
  String get revoking;

  /// The button that ends it, or tries [again].
  String confirmRevoke({required bool again});

  /// It ended.
  String get revoked;

  /// It was not open any more.
  String get invitationGone;

  /// Nobody confirmed that it ended.
  String get revokeUnconfirmed;

  /// The button that starts an invitation.
  String get invite;

  /// The question before it is made.
  String inviteQuestion(String house);

  /// Who can use it.
  String get inviteEffect;

  /// The button that makes it, or tries [again].
  String confirmInvite({required bool again});

  /// While it is made.
  String get inviting;

  /// What to do with the link.
  String get shareAdvice;

  /// The button that shares the link.
  String get shareInvitation;

  /// The answer was no link of this server.
  String get linkUnverified;

  /// Nobody confirmed the invitation.
  String get inviteUnconfirmed;

  /// It is too late to try the same invitation again.
  String get inviteTooLate;
}

/// English.
class EnglishMembersTexts extends MembersTexts {
  /// Creates the texts.
  const EnglishMembersTexts();

  @override
  String get title => 'Household members';
  @override
  String get loading => 'Loading members';
  @override
  String get notLoaded => 'Could not load household members.';
  @override
  String get deniedHousehold => 'Access denied. Check your household.';
  @override
  String get deniedRole => 'Access denied. Check your household role.';
  @override
  String get rolesAdvice =>
      'These roles apply to this household only. Server administration is separate.';
  @override
  String get reload => 'Reload';
  @override
  String get cancel => 'Cancel';
  @override
  String get done => 'Done';
  @override
  String role(String role) => switch (role) {
    'owner' => 'Owner',
    'admin' => 'Admin',
    'member' => 'Member',
    'guest' => 'Guest',
    _ => role,
  };
  @override
  String memberRole(String role, {required bool self}) {
    final name = switch (role) {
      'admin' => 'Household admin',
      'owner' => 'Household owner',
      _ => this.role(role),
    };
    return self ? '$name (you)' : name;
  }

  @override
  String onlyOwner(String house) =>
      'You are the only owner of $house, so you cannot leave it. To leave, first make someone else an owner in web Admin.';
  @override
  String gone(String name, String house, {required bool self}) => self
      ? 'You are no longer a member of $house.'
      : '$name is no longer a member of $house.';
  @override
  String roleChanged(String name, {required bool self}) => self
      ? 'Your role changed, so you are still a member. Check it and try again.'
      : "$name's role changed, so nothing was removed. Check it and try again.";
  @override
  String removed(String name, String house, {required bool self}) => self
      ? 'You left $house. Sign in again to continue.'
      : '$name was removed from $house.';
  @override
  String removalUnconfirmed(String name, {required bool self}) => self
      ? 'No confirmation received. Retry to check your membership.'
      : 'No confirmation received. Retry to check $name.';
  @override
  String remove([String? name]) => name == null ? 'Remove' : 'Remove $name';
  @override
  String removeQuestion(String name, String house, {required bool self}) =>
      self ? 'Leave $house?' : 'Remove $name from $house?';
  @override
  String removeEffect(String name, String house, {required bool self}) => self
      ? 'You lose access to $house at once, and your app passwords and access '
            'tokens for it are deleted. Your own files and photos stay on the '
            'server, where other members cannot open them. Unless you join '
            'again, your private calendar, calendars that only you can see, '
            'your private contacts and your private task list are deleted '
            'after 30 days. Calendars that you share stay for the people who '
            'can see them. What you shared with others stays shared. Stube Hub '
            'signs you out; sign in again to use another household.'
      : '$name loses access to $house at once, and their app passwords and '
            'access tokens for it are deleted. Their own files and photos stay '
            'on the server, where other members cannot open them. Unless they '
            'join again, their private calendar, any calendars that only they '
            'can see, their private contacts and their private task list are '
            'deleted after 30 days. Any calendars that they share stay for the '
            'people who can see them. What they shared with others stays '
            'shared.';
  @override
  String removing({required bool self}) =>
      self ? 'Leaving household' : 'Removing member';
  @override
  String confirmRemoval({required bool self, required bool again}) =>
      switch ((self, again)) {
        (true, false) => 'Leave household',
        (true, true) => 'Retry leaving',
        (false, false) => 'Remove member',
        (false, true) => 'Retry removal',
      };
  @override
  String signOutNotSent(String name) =>
      "$name's role changed, so this request was not sent. Check it and try again.";
  @override
  String signedOut(String name, String house) =>
      '$name was signed out of $house on all devices.';
  @override
  String mayBeSignedOut(String name) =>
      'An earlier request may have signed $name out.';
  @override
  String mayBeSignedIn(String name) =>
      '$name may still be signed in. Retry to make sure.';
  @override
  String notSignedOut(String name) => '$name was not signed out.';
  @override
  String get memberNotFound => 'The server could not find this member.';
  @override
  String get stillAsksForSignIn => 'The server still asks for a newer sign-in.';
  @override
  String get notConfirmed => 'The server did not confirm this.';
  @override
  String signOut([String? name]) => name == null
      ? 'Sign out of all devices'
      : 'Sign $name out of all devices';
  @override
  String signOutQuestion(String name) => 'Sign $name out of all devices?';
  @override
  String signOutEffect(String name, String house) =>
      'Browsers, apps and connected devices such as phone backup lose access '
      'to $house until $name signs in again. $name stays a member and nothing '
      'is deleted. Other households are not affected. You may have to sign in '
      'again yourself first.';
  @override
  String revokeToo(String house) =>
      'Also revoke app passwords and access tokens for $house';
  @override
  String get otherwiseKept => 'Otherwise they keep working.';
  @override
  String get waitingForSignIn => 'Waiting for your sign-in';
  @override
  String get signingOut => 'Signing out';
  @override
  String confirmSignOut({required bool again}) =>
      again ? 'Retry sign-out' : 'Sign out';
  @override
  String stepUp(StepUpProblem problem, {String? house}) => switch (problem) {
    StepUpProblem.cancelled => 'You did not finish signing in.',
    StepUpProblem.denied =>
      'This sign-in was not approved. Use your own account for ${house ?? 'this household'}.',
    StepUpProblem.otherAccount => 'Someone else signed in, so that sign-in was not used. You are still signed in with your own account.',
    StepUpProblem.otherHousehold =>
      'That sign-in was for another household, so it was not used.',
    StepUpProblem.abandoned => 'Your household or sign-in changed.',
    StepUpProblem.failed =>
      'Signing in again did not work. Check your connection and try again.',
  };
  @override
  String get invitations => 'Pending invitations';
  @override
  String get invitationsNotLoaded => 'Could not load invitations.';
  @override
  String get noInvitations => 'No pending invitations.';
  @override
  String invitationState(
    String expires, {
    required int uses,
    required int of,
  }) => 'Expires $expires · used $uses of $of';
  @override
  String get revoke => 'Revoke';
  @override
  String revokeOne(String role, String expires) =>
      'Revoke ${this.role(role)} invitation, expires $expires';
  @override
  String revokeQuestion(String role, String expires) =>
      'Revoke the ${this.role(role)} invitation that expires $expires? Its link stops working.';
  @override
  String get revoking => 'Revoking invitation';
  @override
  String confirmRevoke({required bool again}) =>
      again ? 'Retry revoke' : 'Revoke invitation';
  @override
  String get revoked => 'Invitation revoked.';
  @override
  String get invitationGone =>
      'This invitation is no longer pending. It may have been used, revoked or expired. Check the member list.';
  @override
  String get revokeUnconfirmed =>
      'No confirmation received. Retry to check this invitation.';
  @override
  String get invite => 'Invite a member';
  @override
  String inviteQuestion(String house) => 'Invite a member to $house?';
  @override
  String get inviteEffect =>
      'Anyone with the link can join once as a member within seven days.';
  @override
  String confirmInvite({required bool again}) =>
      again ? 'Retry invitation' : 'Create invitation';
  @override
  String get inviting => 'Creating invitation';
  @override
  String get shareAdvice =>
      'Share this one-use link privately. It stays valid for seven days unless used or revoked.';
  @override
  String get shareInvitation => 'Share invitation address';
  @override
  String get linkUnverified => 'Could not verify the invitation link.';
  @override
  String get inviteUnconfirmed =>
      'No confirmation received. Retry to recover the same invitation.';
  @override
  String get inviteTooLate =>
      'Too late to retry safely. The first invitation may still be valid.';
}
