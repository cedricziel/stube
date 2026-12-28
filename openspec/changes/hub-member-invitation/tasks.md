## 1. Invite a member in Hub

- [x] 1.1 Add member invitations and share only after explicit approval. Prove with `household_switch_test.dart` cases `invite_member_retries_and_shares`, `invite_denied`, `invite_wrong_origin`, `invite_expired_attempt_cannot_post_again` and `invite_expired_during_post_stops_automatic_retry`. Run Flutter tests, analysis, visual and spec checks, verify and applicable PR checks.

## 2. Revoke a pending invitation

- [x] 2.1 List and revoke pending invitations in Household members. Prove with the `pending_invitation*`, `revoke_*` and `new_invitation_appears_without_its_link` cases in `household_switch_test.dart`. Run focused Flutter, visual and spec checks.
