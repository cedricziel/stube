# hub-handoff Specification

## Purpose

Let a person continue the page that is open in Hub on another iPhone, iPad or Mac of theirs through Handoff, and open any page an app declares from a Hub link, without passing on more than the page's address.

## Requirements

### Requirement: A Hub link opens any page an app declares

Hub SHALL open the web address in a `dev.stube.general:/open?url=…` link when it is on the signed-in server, has no query, fragment or user information, and names a route that an enabled app with a tab in Hub declares and that is not a share target. Hub SHALL decide this from the household's app list, SHALL never fetch the address, and SHALL leave access to the app that shows the page. Files folders and files SHALL keep their manifest and lookup checks.

#### Scenario: Page of a hosted app

- **WHEN** Hub receives the address of a note that Notes declares a route for
- **THEN** Hub SHALL close Settings screens above the tabs, select Notes and show that note

#### Scenario: Page of a native app

- **WHEN** Hub receives the address of a list in Tasks
- **THEN** Hub SHALL select Tasks and show that list

#### Scenario: Object the person cannot see

- **WHEN** the address names an object that the server answers with 404 `urn:stube:problem:not-found` for this account
- **THEN** the app SHALL say it cannot show it and reveal nothing about it

#### Scenario: Address that is not a page

- **WHEN** the address is on another server, has a query, names an undeclared route, a share target or an app that is off
- **THEN** Hub SHALL open nothing, send nothing and say so without repeating the address

### Requirement: Hub offers the open page to the person's other Apple devices

On iPhone, iPad and Mac, Hub SHALL offer the page of the selected app through Handoff as its web address without a query. It SHALL offer nothing on Home and Settings. The offer SHALL hold no title, content, account or token and SHALL NOT be eligible for search, prediction or public indexing.

#### Scenario: Person moves to another page

- **WHEN** the person opens a folder and then a file in Files
- **THEN** Hub SHALL offer the file's address and no longer the folder's

#### Scenario: Page without an address

- **WHEN** the app shows a route it does not declare, such as a new form
- **THEN** Hub SHALL offer the app's start page

#### Scenario: Sign-out or household switch

- **WHEN** the person starts signing out or switching household, or the app list can no longer be read
- **THEN** Hub SHALL withdraw the page at once

#### Scenario: Device without Hub

- **WHEN** the person continues the page on an Apple device without Hub
- **THEN** the page's web address SHALL open in the browser, where sign-in and access apply as usual

### Requirement: Hub continues a page from another Apple device

On iPhone, iPad and Mac, Hub SHALL open a page offered through Handoff as it opens a `dev.stube.general:` link, whether Hub is closed or running. It SHALL act as the account and household that are active on the receiving device.

#### Scenario: Hub is closed

- **WHEN** a signed-in person continues a page and Hub is not running
- **THEN** Hub SHALL start, wait for the household's apps and show the page

#### Scenario: Hub is running

- **WHEN** a signed-in person continues a page while Hub shows another one
- **THEN** Hub SHALL show the continued page

#### Scenario: Access denied

- **WHEN** the receiving account may not read the app or the object
- **THEN** Hub SHALL show the refusal it shows for a link and reveal nothing about the object

#### Scenario: Another server or nobody signed in

- **WHEN** the page is on another server
- **THEN** Hub SHALL say so and open nothing
- **AND** when nobody is signed in, Hub SHALL drop the page, and signing in later SHALL open nothing

### Requirement: Native apps in Hub report their page

Photos, Tasks and Tables SHALL tell Hub the declared route they show, so Handoff can offer it. Hub SHALL NOT send that route back to the app as a new request.

#### Scenario: Open another list

- **WHEN** the person chooses another list in Tasks
- **THEN** Hub SHALL offer that list's address and Tasks SHALL NOT read it a second time

#### Scenario: Close the page

- **WHEN** the person returns from a table, album or photo to the app's start page
- **THEN** Hub SHALL offer the start page
