# Tasks

One group, one PR, in order.

## 1. Sign yourself out everywhere: server

Unblocks group 2.

- [ ] 1.1 Move the revocation in `Accounts::delete` into one function that can keep the caller's grant and its linked grants; prove with `tests/sign_out.rs::the_phone_stops_and_this_browser_stays`, `tests/sign_out.rs::linked_grants_stay_with_this_device` and the existing account deletion tests
- [ ] 1.2 `POST /me/sign-out` with both choices; prove with `tests/sign_out.rs::this_device_can_end_too`, `tests/sign_out.rs::app_passwords_and_tokens_end_only_when_chosen`, `tests/sign_out.rs::other_accounts_stay_signed_in`, `tests/sign_out.rs::anonymous_sign_out_is_401` and `tests/sign_out.rs::retry_leaves_a_new_sign_in_alone`
- [ ] 1.3 Refuse an authorization code whose browser sign-in ended; prove with `tests/sign_out.rs::code_from_before_is_refused`
- [ ] 1.4 Regenerate the OpenAPI document and the Dart client; prove with `make api-check`. Add the route to the `verify` skill

## 2. Sign yourself out everywhere: web app

- [ ] 2.1 The action and its dialog under Sessions and devices; prove with `sessions.test.ts` cases for the defaults, both choices, a refusal and an axe check
- [ ] 2.2 Say it in `docs/sign-in-providers.md`, with the lost phone as the example

## 3. Sign a member out of the household: server

Unblocks group 4.

- [ ] 3.1 Migration `memberships_signed_out_at`, and refuse older sign-ins on refresh, exchange and access tokens; prove with `tests/sign_out.rs::device_switched_elsewhere_cannot_come_back` and `tests/sign_out.rs::new_sign_in_works`
- [ ] 3.2 Ask for a new sign-in at `/oauth/authorize`; prove with `tests/sign_out.rs::signed_in_browser_must_sign_in_again` and `tests/sign_out.rs::silent_request_is_login_required`
- [ ] 3.3 `POST /household/members/{account}/sign-out` with its checks; prove with `tests/sign_out.rs::admin_signs_a_member_out`, `tests/sign_out.rs::who_may_sign_whom_out`, `tests/sign_out.rs::old_sign_in_is_step_up_required`, `tests/sign_out.rs::own_account_is_a_conflict` and `tests/sign_out.rs::the_other_household_is_untouched`
- [ ] 3.4 Regenerate the OpenAPI document and the Dart client; prove with `make api-check`. Add the route to the `verify` skill

## 4. Sign a member out of the household: web app

- [ ] 4.1 The action and its confirmation under Members, with the sign-in window when the sign-in is too old; prove with `members.test.ts` cases for the wording, the choice, who is offered it, a refusal and an axe check
- [ ] 4.2 Replace "an administrator cannot sign another person out" in `docs/sign-in-providers.md`

## 5. Finish

- [ ] 5.1 Run the focused checks and the `verify` skill, with every required CI check green
