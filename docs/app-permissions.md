---
description: The questions Stube apps ask on a phone, and what happens if you say no.
slug: permissions
---

# What the apps ask for, and why

[Auf Deutsch](de/app-permissions.md)

This page is about iPhone and Android phones. It covers **Stube Photos** and **Stube Hub**.

If you are new to Stube, start with [Join a household](join-a-household.md).

## Photos and videos

This applies to Stube Photos.

**When.** When you set up backup and choose **Allow access**. The app offers the setup when you first sign in on a phone, or you start it from the Backup screen.

**Why.** The app reads your photos and videos to back them up to your Stube server. You can allow only some of them. Then only those are backed up.

![The Android version of the page Back up your photos, with the buttons Allow access and Not now](images/joining/photo-access.png)

The picture shows the Android version of this page.

**What Stube does not do.** It never changes or deletes the photos and videos on your phone.

**If you say no.** The app cannot back up your photos and videos. You can choose **Not now** and set up backup later.

![The page that says access to photos and videos is off, with the buttons Open settings, Check again and Not now](images/joining/photo-access-off.png)

**Change it later.** On the page above, choose **Open settings**. Allow access, return to the app and choose **Check again**. You can also open your phone's settings and find **Stube Photos**.

## Location saved in photos

This applies to Stube Photos on Android only.

**When.** Android may ask when you allow access to your photos.

**Why.** Many photos contain the place where they were taken. The app needs this access to back up each photo exactly as it is.

**What Stube does not do.** This is not the place where your phone is now. The app does not ask for that.

**If you say no.** Your photos wait and are not backed up. Only your videos are backed up.

**Change it later.** Open your phone's settings. Allow Stube Photos to use your photos and their location. Then choose **Back up now** in the app.

## Notifications

This applies to Stube Photos on iPhone and Android.

**When.** An Android phone with Android 13 or later asks when a backup starts. An iPhone or an Android phone can also ask when you turn on **Tell me when backup is stuck** on the Backup screen. The switch is there while **Keep backing up automatically** is on.

**Why.** On Android, a notification shows how many items are left, or what the backup waits for. With **Tell me when backup is stuck** on, your phone tells you when photos wait and nothing is saved for a day. That notification is called **Backup is stuck** and contains no file names or counts.

**If you say no.** The backup still runs. You do not see these notifications. The switch stays off, and the app says **Notifications are off for Stube Photos.**

**Change it later.** Choose **Open settings** below that message, or open your phone's settings and find **Stube Photos**. Allow notifications. Then turn on **Tell me when backup is stuck** if you want it.

## Saving a picture to an iPhone

This applies to Stube Photos and Stube Hub on iPhone.

**When.** When you save a picture from Stube to your iPhone for the first time. In Stube Photos, choose **Save to iPhone**. In Stube Hub, choose **Send copy**, and then the choice that saves the picture to your iPhone.

**Why.** The app needs access to add the picture to your photo library.

**What Stube does not do.** This access only adds pictures. The app does not read your library with it.

**If you say no.** The picture is not saved to your photo library.

**Change it later.** Open your iPhone's settings, find the app and allow it to add photos. Then try again.

## What the apps do not ask for

The apps do not ask for your camera, your microphone, your contacts, your calendar or the place where your phone is now.

To see your Stube calendar and contacts on your phone, add an account to the phone. [Connect a phone](calendar/README.md#connect-a-phone) explains how. The same setup brings [your task lists](household-tasks.md#use-your-lists-in-the-app-for-reminders) to the app for reminders.

To invite another person, see [Invite someone to your household](invite-someone.md).

<!-- contributors -->

The two pictures are real-widget renders of Stube Photos. To make them again, run this from `clients/apps/photos`:

```sh
for screen in photo-access photo-access-off; do
  PHOTOS_SCREEN_EXPORT_DIR="$PWD/../../../docs/images/joining" \
    flutter test test/screen_export_test.dart --dart-define=PHOTOS_SCREEN=$screen
done
```

<!-- /contributors -->
