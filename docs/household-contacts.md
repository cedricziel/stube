---
description: Keep private and shared contacts and connect them to a phone.
slug: contacts
---

# Household contacts

Each member starts with two address books, on the web, in Hub and on a connected phone:

- **Private** is only for you. No other member can find or open a contact there, not
  even the owner of the household. Whoever runs the server can reach the stored data.
- **Household** is for everyone except guests. They all see, change and delete the same
  contacts.

Stube does not read a phone’s personal address book.

## Find a contact

Open **Contacts** on the web desktop or in Hub. If you signed in to Hub before
Contacts became available, its tab says **Sign in again**. Choose it to give Hub
access to your contacts.

The list shows your address books together. A lock and the name of the address book mark
the contacts that only you see. Clear **Private** or **Household** above the list to hide
one of them. With more address books, choose the button above the list, for example
**All 3 address books**. A hidden address book stays hidden in this browser or app.

Contacts are sorted by name. A title such as "Dr." does not count. Search finds a name, a company, an email address or
any of the phone numbers. A number is found with or without its spaces,
parentheses and dashes.

Search in the web **Launcher** (**Ctrl+K** or **Command+K**) and **Search** on Hub's Home
[find contacts too](general-modules.md#find-a-phone-number-in-hub), also by a nickname, a postal address or a word in the notes. It finds a number by all of its digits
or the first ones. The line under the name says the address book. Choose the
result to open the contact.

- Everyone in your household except guests finds the shared contacts.
- Only you find your private ones. Household owners and admins do not find them, and
  nothing tells them that a contact was left out.
- An assistant or app that you allow to read your contacts finds what you find.
- The server keeps a copy of the words for search. Whoever runs the server can reach the
  stored data, also the copy that search uses.

Contacts from before this version are found after a run in the background.

Choose a contact to see everything a phone saved with it: numbers, emails and
addresses with their labels, birthday, company, job title and notes, further
values such as a nickname or a website, and the photo. A photo that the phone saved
only as a web address is kept but not shown, so nobody outside learns who looks at
it. Tap a number to call it and an email address to write to it. A website opens in
the browser. **Saved by another app** means that the contact holds a value that Stube
keeps but cannot read.

![The list with Private and Household selected and two contacts marked Private, beside the page of Ada Example with a line about who can see the contact and the buttons Move to Private, Edit and ⋯](contacts/contact.png)

Right-click a contact in the list to edit, move or delete it without opening it first. On a
touch screen, press and hold it. With a keyboard, move to it and press Shift+F10 or the menu
key. The names **Private** and **Household** above the list have a menu too.

Choose **More actions → Refresh** to see a change from another device.

<!-- contributors -->

## Try it on two phones

Use two test accounts in the same disposable household and synthetic contacts.
Keep your personal account as the default destination.

For a cross-client check, repeat the search after step 2 below on web and
in Hub. Verify that **Private test** never appears. Change the second
account to a guest and refresh both views. The previous results should
disappear. Use a disposable household for this role change.

<!-- /contributors -->

## Add, change or delete a contact

Choose **New contact**, or open a contact and choose **Edit**. A new contact starts in
**Private**. Choose **Household** under **Address book** to share it. The line below the
choice says who will see it. A contact needs at
least a name, a company, a number or an email address. Everything else is optional.

![The form for a new contact with Private chosen as the address book, a line that only you see the contact, name, company and job title, and Choose photo](contacts/form.png)

- **Photo:** **Choose photo** takes a picture from your device. It is saved at most 512
  pixels wide and high, without the place and camera details of the file, and also
  appears on the connected phones that have the contact. **Remove photo** takes it away.
- **Name:** choose **More name fields** for a title, a middle name, a suffix or
  another name to show in the list.
- **Phone, Email and Address:** **Add number**, **Add email** and **Add address**
  add another entry. Give each one a label, or choose **Own words** and write your
  own. The bin removes an entry.
- **Birthday:** the year can stay empty. The
  [calendar](calendar/README.md#birthdays-of-your-contacts) shows it to everyone who can see
  the contact.

Choose **Save**. Only what you changed is written. Everything else that a phone or
another app saved stays as it is. **Saved by another app** marks a value that you can
keep or remove, but not change here.

| What you see | What to do |
| --- | --- |
| **Try again** | The answer got lost. Choose it to repeat the same save. It is made only once. |
| Someone else changed this contact | You see the newer version and what you had entered. Enter it again where you still want it, then save. A new photo stays chosen. |
| You are signed out | Your text stays on the page. Copy what you need, reload the page and sign in again. |

To remove a contact, open it, choose the **⋯** button, then **Delete** and **Delete contact**. A
**Household** contact disappears for everyone, and from their phones after their next
refresh.

### Bring back a deleted contact

A deleted contact can come back for 30 days. After that it is removed for good.

1. Choose the **⋯** button above the list, then **Recently deleted in Household** or
   **Recently deleted in Private**. With more than two address books, choose the button with
   their number instead, then the menu beside the name and **Recently deleted**.
2. Choose **Restore** beside the contact. It is on every connected phone again after the
   phone's next refresh.

![Recently deleted for the address book Sailing club: Corner shop was deleted on 2 January, and for Ada Example there is the version before a change, each with the last day and Restore](contacts/recently-deleted.png)

![The same window on a phone](contacts/recently-deleted-phone.png)

**Version before the change** is how a contact was before another program, such as
Thunderbird, replaced it. Stube asks before it restores one. If the contact is still there,
its current version is then kept in the same list.

Everyone who can change an address book finds there what was deleted while they could see
it. Who can only see the address book does not find the list.

## Bring contacts from another address book

Most address books can save all their contacts as one `.vcf` file. It may be called
**Export** or **Save as vCard** there. If you can choose a version, any of 2.1, 3.0 and 4.0
works.

1. In **Contacts** on the web or in Hub, choose **More actions → Import contacts**.
2. Choose the address book. **Private** is selected. With **Household**, everyone in your
   household except guests will see and can change the contacts.
3. Choose **Choose file** and select the `.vcf` file. Stube checks it and adds nothing yet.
4. Read what will happen. If a contact is already there with other details, choose
   **Keep what is in Stube** or **Replace with the file**. Replacing removes details that
   only Stube has for that contact.
5. Choose **Add contacts**. The button names the number. Either all of them are added or
   none.

![The import with Private chosen and a file selected: 12 contacts will be added, 2 are already there with other details and can be kept or replaced, and 1 is left out with its reason and line](contacts/import.png)

Photos and details that Stube does not show are kept. A photo that the file holds only as a
web address is not fetched. The file itself is not stored on the server.

| What you see | What it means |
| --- | --- |
| A contact is left out | The list gives the reason and the line of the file. All other contacts are still added. Add this one by hand, or correct the file and import it again. |
| An incomplete name was filled in | The contact had no name, or only a part of one. Stube took it from the company, email address or phone number, or from the other part. |
| It is not known whether the contacts were added | The answer got lost. Choose **Try again**, or import the same file later. Contacts that were added already are not added twice. |
| The file is too large | Stube reads at most 64 MiB and 10,000 contacts at a time. Save your contacts in smaller parts. |
| The file has more contacts than fit | An address book has room for 10,000 contacts. Nothing was added. |

Keep the file until you have looked through your contacts in Stube.

## Keep contacts in an address book of your own

Use another address book to keep contacts apart, for example those of a club. Only you see
it, as with **Private**, until you [share it](#share-an-address-book).

1. Choose **More actions → New address book** and give it a name.
2. Choose it under **Address book** for a new contact or an import. To move a contact that
   you have, open it and choose **Move to another address book**.

Connected phones show the address book after their next refresh.

![The window with all address books: Private, Sailing club and Household, each with a tick to show it, who sees it, and a menu](contacts/books.png)

To rename or delete it, choose the button with the number of address books above the list,
then the menu beside its name. Deleting it also deletes its contacts. **More actions →
Deleted address books** restores it with its contacts for 30 days. **Private** and
**Household** always stay.

## Share an address book

You can share an address book that you added. **Private** always stays only yours.

1. On the web, choose the button with the number of address books above the list, then the
   menu beside the name and **Share address book**.
2. Under **Share with**, choose a person or **Everyone in the household**. That is everyone
   except guests, also people who join later.
3. Choose **Can see** to let them look at the contacts, or **Can change** to also let them
   add, change and delete contacts. Then choose **Share**. Stube asks first and says how
   many contacts they will see.

The same window changes what somebody can do, or stops the sharing. It works at once in
Stube. Connected phones follow at their next refresh. Somebody who can only see the address
book cannot change it on a phone either: Stube refuses the change. Stube cannot take back
what somebody copied before.

Only you can share, rename or delete the address book. Someone you shared it with by name
can leave it with **Leave address book** in the same menu. To get it back, they ask you.

## Save an address book as a file

Choose **More actions → Save Private as a file** or **Save Household as a file**. With more
than two address books, this is in the menu beside each name. On the web
the browser downloads the file. Hub asks where to save it. It has every contact of that
address book with its photo, also contacts that a search hides at the moment. Other
address books, and Stube itself, can import it.

The file is not encrypted. Anyone who has it can read the contacts.

## Share a contact, or make it private

Open the contact and choose **Move to Household** or **Move to Private**. With more
address books, choose **Move to another address book** and then where to. Stube asks
first and says who will see the contact or no longer see it. Everything saved with it
moves along.

A contact that you make private leaves the other members’ phones at their next refresh.
Stube cannot take back what someone copied or exported before.

## Change contacts through an assistant or the API

| Task | API | Assistant tool |
| --- | --- | --- |
| Find contacts | `GET /api/contacts/v1/cards` | `contacts_list_cards` |
| List your address books | `GET /api/contacts/v1/books` | `contacts_list_books` |
| Add an address book that only you see | `POST /api/contacts/v1/books` | `contacts_create_book` |
| Rename one that you added | `PATCH /api/contacts/v1/books/{id}` | `contacts_rename_book` |
| Delete one that you added, with its contacts | `DELETE /api/contacts/v1/books/{id}` | `contacts_delete_book` |
| Restore one within 30 days | `POST /api/contacts/v1/books/{id}/restore` | `contacts_restore_book` |
| Read a whole contact | `GET /api/contacts/v1/cards/{name}` | `contacts_get_card` |
| Create a contact | `POST /api/contacts/v1/cards` | `contacts_create_card` |
| Change any field | `PATCH /api/contacts/v1/cards/{name}` | `contacts_update_card` |
| Delete a contact | `DELETE /api/contacts/v1/cards/{name}` | `contacts_delete_card` |
| List recently deleted contacts | `GET /api/contacts/v1/books/{id}/deletions` | `contacts_list_deletions` |
| Restore a deleted contact within 30 days | `POST /api/contacts/v1/books/{id}/deletions/{deletion}/restore` | `contacts_restore_card` |
| Move a contact to another address book | `POST /api/contacts/v1/cards/{name}/move` | `contacts_move_card` |
| Import a contacts file | `POST /api/contacts/v1/books/{id}/import` | `contacts_import_cards` |
| Save an address book as a file | `GET /api/contacts/v1/books/{id}/export` | None |

Name the address book with its `id` from the list of your address books: in the query as
`?book=` to the API, or as `book` to a tool. Without `book`, a request means
**Household**. A new contact needs `book` in the body, so nothing is shared by accident.
To find contacts in every address book of yours, use `book=all`. A move takes the new
address book as `to`, and its answer holds the contact's new name and revision.
An assistant always asks you before it moves a contact, imports a file, deletes an address
book or restores a deleted contact.

You can add 20 address books. A deleted one counts until it is gone for good, 30 days later.
`?deleted=true` lists those that you can still restore. Connected phones show an added address
book with its name after their next refresh. A phone cannot add or rename one.

To import, send the `.vcf` file as the body with `Content-Type: text/vcard`. Add
`?dry_run=true` to get the report without storing anything, and `?replace=true` to replace
contacts that differ. The `{id}` is the last part of the address book's `id`. An import
needs no idempotency key, because sending a file again adds nothing. A tool takes files of
at most 1 MiB.

Read the contact first. Send its `revision` with a change, a move or a deletion: in
`If-Match` with quotation marks to the API, or as `revision` to a tool. If someone
saved a newer version, the answer is 412 and nothing changes. Send only the fields
to change. Every other field stays as the phone saved it. A list, such as `phones`,
replaces the whole list, and an entry stays when you send its `id`. For example, this
body corrects the second of two numbers:

```json
{"phones": [{"id": 0}, {"id": 1, "value": "+1 202 555 0101"}]}
```

Use a fresh idempotency key for each change and keep it for retries. The older
`PUT /api/contacts/v1/cards/phone` and `contacts_update_phone` change only the first
number and are deprecated.

## Connect

Your server needs HTTPS. Contacts is on unless a household owner or admin turned it off
in **Admin → Apps**. Each person connects with their own account.

### Set up an iPhone, iPad or Mac

No one has tried this on a real device yet. The words on your device can differ. If a
step fails, connect by hand as described below.

If you added Calendar, Contacts or Tasks of this household to the device by hand before,
remove those accounts from the device first. Otherwise you see everything twice.

1. On the device itself, open **Contacts** in Hub or on the web in Safari. Choose
   **More actions**, then **Connect a phone** and **Set up this device**. Hub continues in your default
   browser, which must be Safari.
2. Check the device name and the apps, then choose **Continue**. Every app that is on is selected. The server may
   ask for a new sign-in first. If the name is already connected, the setup replaces that
   connection as soon as the device uses the new one. A connection that also opens an app
   you did not choose stays. You can disconnect it in **Connected phones**. For a name that is
   already connected, the button says **Replace and continue**.
3. The next page names the server, the account and the device. Check that the account is
   yours. With someone else's link, what you add to these apps on the device goes to
   them. Choose **Download setup file**. The link works once and for 10 minutes. It also
   ends when you sign out of Stube or change your password. If no file arrives, choose
   **No file arrived** on the same page.
4. Install the file:
   - **iPhone or iPad:** open **Settings** and tap the downloaded profile, or look under
     **General → VPN & Device Management**. Tap **Install** within 8 minutes, or the
     device deletes the file.
   - **Mac:** open the file, then **System Settings → General → Device Management**, and
     install the profile. Then delete `stube.mobileconfig` from **Downloads**. It holds a
     readable password for the apps you chose.

The device calls the file unsigned, because a home server has no certificate that Apple
knows. Check that the server address in it is yours. Photos and Files are not part of
the setup: they have their own Stube apps.

To set up a phone or tablet from a computer, open **Contacts** on the web there, choose
**More actions**, then **Connect a phone** and **Set up another device**. Name the device and choose
**Show code**. Scan the code with the device's camera, open it in Safari and go on with
step 3. The code works once and for 10 minutes. Do not show it to anyone else, because it
connects a device to your account.

### Set up an Android phone

No one has tried this on a real device yet. Android needs an extra app: install **DAVx5**
first.

1. On the phone, open **Contacts** in Hub or on the web. Choose **More actions**, then **Connect a phone** and
   **Set up this device**, or scan the code from **Set up another device**.
2. Check that the account on the next page is yours, and choose **Continue with DAVx5**.
3. Choose **Open DAVx5**. The server, username and password are filled in. Finish adding
   the account there. Then select **Private** and **Household** under CardDAV and under
   CalDAV.
4. Close the page. Its button holds a password for the apps you chose.

The button opens only DAVx5, so no other app gets the password. If DAVx5 is not installed,
the browser may show it in the app store: install it, go back to the page and choose the
button again. If DAVx5 is installed and nothing opens, your browser cannot open apps this
way. Disconnect the device under **Connect a phone** and connect by hand as described below.

To remove the setup, remove the account in DAVx5.

### Remove an Apple setup or stop a device

To remove the setup, remove the profile in the same place on the device. Its accounts and
their data leave the device with it. To stop a device that you do not have, choose
**Disconnect** in **Connected phones**. It then gets no new data, but what it already
downloaded stays until the profile is removed.

### Connect by hand

1. Each member opens **Contacts** on the web or in Hub and chooses
   **More actions**, then **Connect a phone**. The page shows the server address, which ends in
   `/dav/contacts/`, and the username.
2. Choose **Create app password** and name the phone. The password opens
   Contacts only and is shown once. The server may ask for a new sign-in first.
   Create one password for each phone.
3. Add the account on the phone.
   - **iPhone:** open **Settings → Apps → Contacts → Contact Accounts → Add
     Account → Other → Add CardDAV Account**. Before iOS 18, start at
     **Settings → Contacts → Accounts**.
   - **Mac:** open **System Settings → Internet Accounts → Add Account → Add
     Other Account → CardDAV account**. If the Mac asks for an account type,
     choose **Manual**.
   - **Android:** Android has no CardDAV account of its own. Install an app
     that syncs CardDAV and add the account there.
4. Enter the server address, username and app password. Select **Private** and
   **Household**. Stop if the client asks to merge or upload all local contacts.

> **Thunderbird on a computer:** contacts that you add, change or delete in Thunderbird arrive
> in Stube. If somebody changed the same contact in the meantime, the version from Thunderbird
> counts. The other one stays under
> [**Recently deleted**](#bring-back-a-deleted-contact) for 30 days. If the connection breaks
> while Thunderbird saves, check that the change
> arrived in Stube. In one of our tries it was lost.

### Which address book to use

Your device shows two address books. Contacts in **Private** are only for you. Everyone in
the household except guests sees and changes the contacts in **Household**. If you are a
guest, your device shows no **Household**, and **Private** only if you were a member before.

The device decides where it saves a new contact, and it may choose **Household**. Save a
test contact on the device, then find it in Stube: its page says **Private** or
**Household**. On an iPhone, **Settings → Apps → Contacts → Default Account** sets where new
contacts go. If you cannot choose **Private** there, add private contacts in Stube.

If you connected the device before Stube had private address books, **Household** keeps
working and **Private** may appear by itself. If it does not, remove the account from the
device and set it up again. Contacts that are saved in Stube come back.

### See and disconnect phones

**Connected phones** on the same page lists each password with its last use.
**Disconnect** asks first and then revokes one, for example after a lost phone.
It names any other app that the password also opens. If an older Hub
cannot open the page, use **Settings → App passwords and tokens** on the web.

## What happens when someone leaves

What you add to the household's address book stays when you leave. Nobody can read your
private address book then, not even the owner of the household or you. It is kept for 30
days: if you join the same household again in that time, it is yours as before. Connect your
phone again, because old app passwords do not work any more. After 30 days it is deleted. To
take your contacts with you, save **Private** and the address books that you added as files
before you leave, as described above. **Settings → My data → Export my data** on the web has them too.

The same holds for address books that you added and only you see. One that you shared stays
for the people who have it.

**Take over an address book whose owner has left.** After 30 days, or when they deleted their
account, an address book that they shared has no owner any more, and the list says "Its owner
has left". Open the menu beside it, choose **Take over address book** and confirm. You become
its owner, so you can share, rename and delete it. Nobody else gets or loses access. You can
do this if you can change the address book. If nobody can change it, everyone who sees it
can. The first person who confirms gets it, and an owner who joins again later does not get
it back.

A guest keeps the private address book that they had as a member, and does not see the
household's contacts.

<!-- contributors -->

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
4. Disconnect B under **Connect a phone**. Check that another refresh fails. Previously
   downloaded copies can remain on B. Remove the test accounts and copies.

Record each phone OS and CardDAV client version, whether each step passed
and the first failure. Keep credentials and card contents out of the report.
No device combination has been verified yet.

## Compatibility limits

This experimental profile uses vCard 3.0 with UID, FN and N. Each resource
holds one card up to 1 MiB, including an embedded photo. A book holds up to
10,000 cards. A client that names a version changes or deletes only that one. Without
`If-Match` and `If-None-Match`, the write counts and Stube keeps the version before for 30
days. Such a card may be vCard 4.0 and is stored as 3.0. Clients must use simple resource
names and full ETag listings. Addressbook-multiget accepts up to 100 absolute paths and
returns up to 16 MiB of whole cards per request, answering 507 for each card
beyond that so it can be asked for again. Clients requiring addressbook-query, incremental sync or vCard 4.0
may fail. Keep the source contacts until you have checked the export.

The synthetic gateway test runs with
`cargo test -p stube --test contacts --test contacts_read --test contacts_photo --test contacts_change --test contacts_private --test contacts_import --test contacts_export --test contacts_added --test contacts_kept --test contacts_restore --test contacts_overwrite`. It exercises
two accounts, private address books and membership removal. The phone steps above remain a separate check.

The pictures are the real page with synthetic contacts. To render them again, run
`make web`, then this from the repository root:

```sh
CONTACTS_SHOTS=docs/contacts pnpm exec vitest run --project module-host-page-e2e contacts
```

<!-- /contributors -->
