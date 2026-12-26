# Try a shared number on two phones

Use two test accounts in the same disposable household and synthetic contacts.
Every member except guests can read, change and delete every card in
**Household**. Keep your personal account as the default destination.
Stube cannot distinguish a private card deliberately saved to Household.

## Find a number in Stube

If you signed in to Hub before Contacts became available, sign out and
sign in again to request access to the module.

With Contacts enabled, open **Contacts** on the web desktop or in Hub.
Search by name or number. Spaces, parentheses and dashes in a number
do not affect the search. Only the first number on each card appears.
Choose **Refresh** to see a change from another device. Stube does not
read your phone’s personal address book.

For a cross-client check, repeat the search after step 2 below on web and
in Hub. Verify that **Private test** never appears. Change the second
account to a guest and refresh both views. The previous results should
disappear. Use a disposable household for this role change.

## Share or correct a number

Choose **New contact**, enter a name and a number, then choose **Share
contact**. Use **Edit** beside a name and **Save number** to change its
first number. If another member changed the card first, check the refreshed
number before editing again. Use **Retry save** after a connection loss
to repeat the same request safely. Use CardDAV for other fields, encoded
numbers, import and export.

On a separate trial, create **Shop test** on web, correct it in Hub as
another member, then refresh web and export through CardDAV. Check for one
corrected entry. The matching operations are GET and POST
`/api/contacts/v1/cards` and PUT `/api/contacts/v1/cards/phone`, or
`contacts_list_cards`, `contacts_create_card` and `contacts_update_phone`.
Use the current `href` and `revision` from the list when correcting a number.
Use one fresh idempotency key per change and keep it for retries.

## Connect

1. On a test server built with `cargo build -p stube --features contacts`,
   enable Contacts for the household and use HTTPS.
2. Each member opens **Settings → App passwords and tokens → Create app password**,
   chooses **Contacts** only and creates a separate password for their phone.
3. Add a CardDAV account to each phone with that member's username and app
   password. Use the server's HTTPS address for discovery or the explicit
   path `/dav/contacts/`. Add the trailing slash to the URL shown in Settings.
   Select **Household**.
   Stop if the client asks to merge or upload all local contacts.

## Check the result

1. On phone A save **Private test** in the personal account. Import only
   **School test** and **Shop test** into Household. Give Shop test the
   number `+1 202 555 0100`.
2. Refresh phone B. Filter to Household. Check that exactly the two shared
   cards appear. On A change Shop test to `+1 202 555 0101` and sync again.
3. Refresh B without editing. Check that one Shop test shows the new number.
   Export only Household to a .vcf file. Open it as text outside Stube.
   Check for two cards, the corrected number, no old number and no Private
   test. Confirm Private test remains on A in the personal account.
4. Revoke B's app password. Check that another refresh fails. Previously
   downloaded copies can remain on B. Remove the test accounts and copies.

Record each phone OS and CardDAV client version, whether each step passed
and the first failure. Keep credentials and card contents out of the report.
No device combination has been verified yet.

## Compatibility limits

This experimental profile uses vCard 3.0 with UID, FN and N. Each resource
holds one card up to 1 MiB, including an embedded photo. A book holds up to
2,000 cards. Clients must use conditional writes, simple resource names and
full ETag listings. Addressbook-multiget accepts up to 100 absolute paths and
returns up to 16 MiB of whole cards per request, answering 507 for each card
beyond that so it can be asked for again. Clients requiring addressbook-query, incremental sync or vCard 4.0
may fail. Keep the source contacts until you have checked the export.

The synthetic gateway test runs with
`cargo test -p stube --features contacts --test contacts`. It exercises two
accounts and membership removal. The phone steps above remain a separate check.
