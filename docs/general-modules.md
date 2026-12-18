# Open your apps in the browser

Stube Hub shows the apps your household has turned on. To change households, go to **Settings → Household** and choose one. If you belong to one household, Settings shows its name without a chooser.

**Open in browser** uses your browser’s own sign-in. If you belong to several households, check the active household in the browser before uploading or changing files.

The screens below are synthetic real-widget renders of the Hub UI. They use a fake account at `https://home.example.org` and synthetic modules, not a screenshot of a person's device or account.

## Open an app

Choose the app's tab at the bottom of the screen, then choose **Open in browser**. The app opens at `https://<your server>/app/<app>`. Hub never puts a sign-in token in that address.

![A Hub app page with its mode, address and Open in browser](images/general-modules/files-page.png)

If the browser cannot open, the page says so. Choose **Try again** to repeat it.

## See every app

Choose **Settings**, then **Modules**. The list shows every app your household has turned on, including apps that have no tab, with its version and its address. Each row has its own **Open in browser**. Choose Back to return to Settings.

![Settings → Modules with an Open in browser action on each row](images/general-modules/modules.png)

The lists follow your server. When an app is turned off, its tab and row disappear the next time Hub refreshes (when you return to the app). If your sign-in can no longer read the list, Hub asks you to sign in again and shows no app until you do.

## Regenerate the sample renders

From `clients/` on a Mac with Arial installed (set `GENERAL_SCREEN_EXPORT_FONT` to another TrueType font elsewhere). Run `flutter precache --material` if the Material Icons font is missing. The images are 393 × 852 logical pixels at 3×, light theme, 1× text scale.

```sh
for screen in files-page modules; do
  GENERAL_SCREEN_EXPORT_DIR=../docs/images/general-modules \
    flutter test apps/general/test/screen_export_test.dart --dart-define=GENERAL_SCREEN=$screen
done
```
