# Spec Delta: manage-mounts

## Purpose

Lets a household admin manage the server's folders shown in Files, and a server admin decide who may use them, from the web and from Hub, without a terminal.

## ADDED Requirements

### Requirement: A household admin manages mounted folders in Files

Files SHALL offer household owners and admins a page, on the web and in Hub, that lists the attached folders and those the household may attach, and that attaches with a name and a place, starts a scan and detaches. The page SHALL say who will see the files before attaching, and that the files on the disk stay before detaching. It SHALL work at a width of 360 px.

#### Scenario: Attach and open

- **WHEN** an admin chooses an offered folder, keeps its name, chooses the `Family` space and attaches it
- **THEN** the page lists it with the state "Scanning" and its item count, and opening it shows its files once they are found

#### Scenario: Detach

- **WHEN** the admin detaches the folder and confirms
- **THEN** the folder leaves Files, is offered again, and every file on the disk is unchanged

#### Scenario: Attach without an answer

- **WHEN** the connection is lost while an attach request runs and the admin tries again
- **THEN** the page sends the same request with the same `Idempotency-Key` and one attachment exists

#### Scenario: Member

- **WHEN** a household member opens the page by its address
- **THEN** `GET /api/files/v1/mounts` answers 403 with problem type `urn:stube:problem:forbidden`, and the page shows no folder and no control

#### Scenario: Admin of another household

- **WHEN** an admin of a household that may not use folder `media` opens the page
- **THEN** no response names `media`, and `GET /api/files/v1/mounts/{id}` with the other household's attachment answers 404 with problem type `urn:stube:problem:not-found`

### Requirement: A mount says what is wrong with it

`GET /api/files/v1/mounts` and `GET /api/files/v1/mounts/{id}` SHALL report `problem` (`not_allowed`, `server_folder`, `missing`, `unreadable`, `empty`, `replaced`, `scan_failed` or null), `entries` and, after a finished full scan, `last_scan`. An empty directory where entries were known SHALL be `empty` even when its identity changed. No response SHALL contain a host path.

#### Scenario: Disk unmounted

- **WHEN** a disk with 1204 indexed items is unmounted, leaving an empty directory, and a scan has run
- **THEN** the mount reports `state: "unavailable"`, `problem: "empty"` and `entries: 1204`, and the page advises to connect the disk

#### Scenario: Accepting an empty folder

- **WHEN** the admin chooses to use the empty folder
- **THEN** the page asks first and says that Files removes what it still lists

#### Scenario: Member asks

- **WHEN** a member calls either route
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

### Requirement: A scan request looks for a returned folder

`POST /api/files/v1/mounts/{id}/scan` without a decision SHALL, for an `unavailable` mount that the household may use, make the mount `ready` and queue one full scan when its directory is readable, has the recorded identity and is not empty where entries are known. Otherwise it SHALL answer 409 with problem type `urn:stube:problem:files:mount-not-ready`.

#### Scenario: Disk connected again

- **WHEN** the disk is back and the admin asks for a scan
- **THEN** the response is 202, the mount is `ready` and one scan is queued

#### Scenario: Disk still away

- **WHEN** the directory is missing and the admin asks for a scan
- **THEN** the response is 409 with problem type `urn:stube:problem:files:mount-not-ready` and no scan is queued

#### Scenario: Retried request

- **WHEN** the admin repeats the request with the same `Idempotency-Key`
- **THEN** the stored 202 is returned and one scan is queued

#### Scenario: Member asks for a scan

- **WHEN** a member sends the request
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden`

### Requirement: A server admin chooses households in Admin

Admin SHALL show a server admin every configured folder with its path and the households that may use it, and SHALL change that list after a step-up. A household admin who is not a server admin SHALL see neither the section nor a path.

#### Scenario: Offer a folder to a household

- **WHEN** a server admin adds household H to `media` and confirms with their sign-in
- **THEN** an admin of H finds `media` on the Mounts page

#### Scenario: Household admin

- **WHEN** a household admin without `instance:admin` opens Admin
- **THEN** the section is absent, and `GET /api/v1/admin/files/mounts` answers 403 with problem type `urn:stube:problem:forbidden`

### Requirement: A server admin sees the households by name

`GET /api/v1/admin/households` SHALL list the `id` and `name` of every household that is not deleted, for a server admin with an `instance:admin` token only. It SHALL NOT contain members, settings or data of a household.

#### Scenario: Choosing a household

- **WHEN** a server admin who belongs to no household calls the route
- **THEN** the response is 200 and names every household

#### Scenario: Household owner lists households

- **WHEN** a household owner without the server-admin flag calls it
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden` and names no household

### Requirement: The assistant manages mounted folders

MCP tools SHALL list, attach, scan and detach through the services and the authorization check of the REST routes. Attaching and detaching SHALL need the person's confirmation. The server admin's household list SHALL stay outside MCP, with a documented exemption, because it needs a step-up.

#### Scenario: Same result over both paths

- **WHEN** an admin lists mounts with the tool and with `GET /api/files/v1/mounts`
- **THEN** both return the same mounts with the same members

#### Scenario: Member over MCP

- **WHEN** a member calls any of the tools
- **THEN** the tool fails with problem type `urn:stube:problem:forbidden`, as REST does

#### Scenario: Retried detach

- **WHEN** a detach is repeated with the same idempotency key
- **THEN** the same job is returned and nothing else changes

### Requirement: No mount reaches the server's own folders

The server SHALL NOT open or list a mounted folder that equals, contains or lies in its data, blob, staging or scratch folder, or that contains its master key, update record, settings file or other files that hold a secret of the server, also under a second name through a bind mount. It SHALL check the opened folder for each use, SHALL treat a doubt as an overlap and SHALL NOT tell a module any path. An overlap not already refused at start SHALL make only that mount unavailable.

#### Scenario: Data folder under a second name

- **WHEN** the data folder is also bound to `/srv/media/server`, and `/srv/media` is a configured mount
- **THEN** the server starts, the mount is unavailable, no file of it can be opened, and a server admin reads what to change

#### Scenario: Folder that holds a secret of the server

- **WHEN** the server reads its database address from a file in `/srv/keys`, and `/srv/keys` is a configured mount
- **THEN** the mount is unavailable and no file of it can be opened

#### Scenario: Folder beside the data folder

- **WHEN** the mount and the data folder are different folders of one disk, and neither contains the other
- **THEN** the mount works

### Requirement: A server admin adds folders in the app

A server admin SHALL add, rename and remove folders inside the top folders that the settings file names, after a step-up and without a restart. The server SHALL accept a top folder's ID and a relative path only, SHALL refuse a hidden folder, a link and another filesystem in that path, and SHALL NOT change the path of an added folder later. It SHALL show paths to server admins only. At most 50 folders can be added.

#### Scenario: Add a folder

- **WHEN** a server admin adds `films` of the top folder `media` with the label "Films" and offers it to household H
- **THEN** an admin of H finds "Films" on the Mounts page, without its path

#### Scenario: Path that leaves the top folder

- **WHEN** the path is absolute, contains `..`, or leads over a link
- **THEN** the response is 400 with problem type `urn:stube:problem:validation` and nothing is stored

#### Scenario: The server's own folders are not offered

- **WHEN** a server admin lists a top folder that also holds the server's data folder, or adds a folder that overlaps it
- **THEN** the list leaves that folder out and is not cached, and adding answers 400 without saying which folder of the server it overlaps

#### Scenario: Swapped after adding

- **WHEN** the added folder is replaced by a link to another folder
- **THEN** nothing of the other folder is listed or opened, and the mount becomes unavailable

#### Scenario: Household owner

- **WHEN** a household owner who is not a server admin calls any of these routes
- **THEN** the response is 403 with problem type `urn:stube:problem:forbidden` and names no folder

#### Scenario: Removed folder

- **WHEN** a server admin removes a folder that is offered to two households
- **THEN** the question names the two, the folder becomes unavailable for them, and every file on the disk is unchanged

#### Scenario: Two admins at once

- **WHEN** a rename carries the version from before another admin's change
- **THEN** the response is 412 and the other change stays

#### Scenario: Two admins on the page

- **WHEN** an admin saves the households of a folder that another admin changed or removed meanwhile
- **THEN** the page saves nothing, says so and shows the folder as it is now

#### Scenario: Restored on another computer

- **WHEN** a backup that holds added folders is restored
- **THEN** each is unavailable until a server admin confirms it, and nothing recorded for the households is deleted

### Requirement: Changes for server admins only are recorded

The server SHALL record who added, renamed or removed a folder or changed its households, with the top folder, the relative path and the households, in the transaction of the change. Only a server admin SHALL read these entries. An entry SHALL NOT be changed, and SHALL be kept when its account is deleted, until the retention time ends.

#### Scenario: Household admin reads the audit logs

- **WHEN** a household admin reads every audit route they may call
- **THEN** no entry names a path of the server

#### Scenario: Refused change

- **WHEN** a change fails
- **THEN** no entry is written
