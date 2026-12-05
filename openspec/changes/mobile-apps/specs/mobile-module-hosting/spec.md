# Spec Delta: mobile-module-hosting

## Purpose

Lets a module's UI run in the General app either as a compiled-in native Flutter package or as its web bundle in a platform webview, through a bridge that implements the same `ModuleContext` the web desktop gives it, within the App Store and Play rules for downloaded HTML5 software.

## ADDED Requirements

### Requirement: Native packages are preferred when compatible

For each module enabled for the household, the General app SHALL use a compiled-in `NativeModule` whose contract range admits the server's `ModuleContext` contract major, otherwise the module's web bundle through `ModuleWebView`, otherwise list the module with "Open in browser".

#### Scenario: Photos compiled in

- **WHEN** the household has photos enabled and the app includes `stube_photos`
- **THEN** the Photos destination renders the native timeline

#### Scenario: Files as web bundle

- **WHEN** files is enabled and no native package for files is compiled in
- **THEN** the Files destination renders the files web bundle in a webview

#### Scenario: Module without any UI

- **WHEN** an enabled module declares a nav entry but ships neither a native package nor a web bundle
- **THEN** the destination shows "Open in browser", which opens the module's web route in the platform browser

### Requirement: Webview sessions come from a handoff, not from tokens

`ModuleWebView` SHALL obtain a browser session for the webview by redeeming a single-use handoff code from the server, so the session cookie is set in the webview's own cookie store and no access or refresh token is ever available to JavaScript. Signing out SHALL clear the webview cookie store.

#### Scenario: Open a web module

- **WHEN** the person opens Files for the first time after signing in
- **THEN** the app redeems a handoff code, the webview receives the session cookie, and the files bundle's API calls succeed with that cookie

#### Scenario: Token lookup from JavaScript

- **WHEN** a module bundle inspects `document.cookie`, `localStorage` and the bridge for tokens
- **THEN** it finds no access token, refresh token or session cookie value

#### Scenario: Session revoked

- **WHEN** the app's refresh family is revoked from the web Settings app and the webview's next API call answers 401 `urn:stube:problem:unauthenticated`
- **THEN** the webview content is replaced by the app's "Sign in again" screen

### Requirement: The bridge implements ModuleContext

The host page SHALL mount a module bundle with a `ctx` implementing every member of the web `ModuleContext` for its contract version: `contractVersion`, `basePath`, `navigate`, `onRouteChange`, `api.fetch`, `theme`, title and badge setters, `open` for other objects, and background surfaces. Members without a mobile meaning (window id, drag and drop between windows) SHALL be present and report "unsupported" as the contract defines for optional members.

#### Scenario: Module navigates

- **WHEN** the files bundle calls `ctx.navigate('/files/folder/stube:files:folder:0190…')`
- **THEN** the app records the route, updates its back stack, and the system back gesture returns to the previous route

#### Scenario: Open another module's object

- **WHEN** the files bundle calls `ctx.open('stube:photos:asset:0190…')`
- **THEN** the app resolves the object and opens the native photos viewer for it

#### Scenario: Open an object the person cannot see

- **WHEN** a bundle calls `ctx.open` with a global id that object resolution reports in `not_found`
- **THEN** the call rejects with a not-found error and the app shows nothing

#### Scenario: Theme changes

- **WHEN** the phone switches to dark mode while a web module is open
- **THEN** the bridge pushes the dark theme to `ctx` and the module re-renders with it

#### Scenario: New contract member missing

- **WHEN** client-architecture adds a `ModuleContext` member and the bridge does not implement it or mark it unsupported
- **THEN** the test `bridge_covers_module_context_members` fails

### Requirement: Contract versions are checked before mounting

The app SHALL compare the module bundle's contract version from the module manifest with the bridge's supported range before loading the bundle, and SHALL NOT mount a bundle whose major version it does not support.

#### Scenario: Newer contract

- **WHEN** the server's files bundle requires `ModuleContext` 2.x and the app supports 1.x
- **THEN** the app shows "This module needs a newer app" with "Open in browser"

### Requirement: The webview is confined to the server

The webview SHALL load only same-origin content from the server's `public_url`, SHALL open other origins in the platform browser, SHALL open the server's `/login`, `/oauth/` and `/account/` pages in the platform browser, SHALL expose no native API beyond the bridge's `ModuleContext` members, and SHALL ask the person per module before granting camera, microphone or location access to web content.

#### Scenario: External link

- **WHEN** a module page links to `https://example.com/help`
- **THEN** the link opens in the platform browser and the webview stays on the module

#### Scenario: Camera request

- **WHEN** a web module requests the camera for the first time
- **THEN** the app asks "Allow Files to use the camera?" and grants it only if the person agrees, remembering the choice per module

#### Scenario: Sign-in page inside the webview

- **WHEN** a module page navigates to `/oauth/authorize`
- **THEN** the webview cancels the navigation and the app starts sign-in in the platform browser

### Requirement: Background surfaces stay alive

A module that registers a background surface through `ModuleContext` SHALL keep its webview alive while the person switches to other destinations, with at most one such webview at a time; registering a second one SHALL replace the first.

#### Scenario: Music keeps playing while browsing files

- **WHEN** the music bundle registers its mini-player surface and the person switches to Files with the app in the foreground
- **THEN** playback continues and the mini-player bar stays visible above the navigation
