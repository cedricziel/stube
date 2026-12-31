---
description: Open your invitation, create your account and set up the apps.
slug: join
---

# Join a household

[Auf Deutsch](de/join-a-household.md)

Stube is a home server. Someone you know runs it and has invited you. You get files, photos, calendar and contacts there.

## What you need

- The invitation link that the person sent you.
- A phone or computer with a web browser.

## Create your account

1. Open the invitation link.
2. Enter a **Username**. Use small letters, numbers, dot, underscore or hyphen.
3. Enter **Your name**.

   ![The join page with a username, a name and the button Create a passkey and join](images/joining/join.png)

4. Choose **Create a passkey and join**. Your device asks you to confirm.

A passkey lets you sign in without a password. You unlock it with your face, your fingerprint or your device PIN, and there is nothing to remember.

### Use a password instead

You can use a password and an authenticator app instead. An authenticator app shows a new six-digit code again and again.

1. Find the **Key** on the join page, below the passkey button. Add the key to your authenticator app. You can also choose **Open in authenticator app**.
2. Enter a password with 12 to 128 characters.
3. Enter the code from the authenticator app.
4. Choose **Create account with a password**.

## Save your recovery codes

A recovery code signs you in if you lose your passkey or your authenticator app. Each code works once. Keep the codes somewhere else than this device, for example on paper.

1. Choose **Show recovery codes**.

   ![The page Save recovery codes with the button Show recovery codes and the link Later](images/joining/recovery-offer.png)

2. Save the codes. Stube shows them only now.
3. Choose **I saved them**.

You can also choose **Later** and create the codes another time, in **Settings** under **Security**.

## Open Stube

1. The next page is **Continue as** with your name. Choose **Continue**.

   ![The page Continue as Mara with the buttons Continue, Cancel and Use another account](images/joining/continue.png)

2. Stube opens **Home**, which shows a tile for each of your apps.

   ![Home on a phone with a greeting and a tile for each app, such as Contacts, Files and Photos](images/joining/apps-phone.png)

## Choose your language

Stube uses the language of your browser or phone: English or German. To choose yourself:

1. On the web, open **Settings**, then **Language**.

   ![The page Language with the choices Same as this device, English, Deutsch (du) and Deutsch (Sie)](images/joining/language.png)

2. Choose a language, then **Save**.

**Deutsch (du)** addresses you informally, **Deutsch (Sie)** formally. The choice belongs to your account, so it applies on all your devices. In the apps you find **Language** too: in Hub under **Account**, in Photos in the settings behind your picture.

## Set up the apps on your phone

There are two apps: **Stube Hub** for your household's apps, and **Stube Photos** for photos and photo backup. Ask the person who invited you where to get them.

If you already created your account:

1. Open the app and choose **Connect to your Stube**.
2. Type the address. It is the part of your invitation link before `/invite`.
3. Choose **Connect**.
4. Choose **Sign in with browser** and sign in. Then return to the app.

If you start in the app and have not joined yet:

1. Choose **I have an invitation link**. If your version of the app does not show it, open the link in your browser instead and create your account there.
2. Paste the link.

   ![The app page Use your invitation with a field for the invitation link and the button Open invitation](images/joining/invitation.png)

3. Choose **Open invitation**. You join in your browser.
4. Return to the app and choose **Sign in with browser**.

Your phone may ask for permissions. [What the apps ask for, and why](app-permissions.md) explains them.

## First things to do

- [Back up the photos on your phone](photos-getting-started.md#set-up-backup).
- [Add the calendar and contacts to your device](calendar/README.md#connect-a-phone).
- To find files that others share with you, open **Files** and choose **Shared with me**. See [Use Files in Hub](general-modules.md#use-files-in-hub).

## If something goes wrong

- **This invitation is not valid.** The link has expired, was taken back or was already used. Ask for a new link.
- **That username is taken. Choose another one.** Enter a different username.
- **That code does not match. Enter the number your authenticator shows now.** Type the newest code from your authenticator app.
- **No passkey was added.** Choose **Create a passkey and join** again, or use a password.
- **There is no button Create a passkey and join.** Use a password instead.

Do you want to invite someone yourself? An owner or admin can follow [Invite someone to your household](invite-someone.md).

<!-- contributors -->

`invitation.png` is a real-widget render of Stube Photos. The other pictures come from the same run as those in [Invite someone to your household](invite-someone.md), which shows the command.

To make `invitation.png` again, run this from `clients/apps/photos`:

```sh
PHOTOS_SCREEN_EXPORT_DIR="$PWD/../../../docs/images/joining" \
  flutter test test/screen_export_test.dart --dart-define=PHOTOS_SCREEN=invitation
```

<!-- /contributors -->
