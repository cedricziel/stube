# module-installation Specification

## Purpose

Let an instance administrator install, update and go back to a module that its author published on GitHub, without access to the server's files and without running code that nobody reviewed.

## Requirements

### Requirement: Only an instance administrator installs modules

Every operation of this capability SHALL require `instance:admin`, and every change a recent sign-in. It SHALL exist only over REST and on the web.

#### Scenario: Household administrator
- **WHEN** an account with `core:admin` but without `instance:admin` lists, requests, approves, stops or discards a version
- **THEN** the response is 403 `urn:stube:problem:forbidden` and nothing changes

#### Scenario: Old sign-in
- **WHEN** an instance administrator whose sign-in is older than the limit requests or approves a version
- **THEN** the response is 401 `urn:stube:problem:step-up-required`, and the web page asks for the sign-in and continues

#### Scenario: Assistant
- **WHEN** an MCP client lists tools
- **THEN** no tool requests, approves, stops or discards a module version

#### Scenario: Switched off
- **WHEN** the operator sets `install = false` and restarts
- **THEN** the server loads no installed module, answers requests and approvals with 409 `urn:stube:problem:conflict`, and still loads the operator's folder

### Requirement: Request one exact version

An administrator SHALL name a public GitHub repository and one exact version. The server SHALL download it in the background, not while answering.

#### Scenario: Version is found
- **WHEN** the administrator asks for version 1.0.0 of a repository whose release holds `module.toml` and `module.wasm`
- **THEN** the answer names the request at once, and its state moves from `fetching` to `ready`

#### Scenario: Request is repeated
- **WHEN** the same request is sent again with the same `Idempotency-Key`
- **THEN** the answer is the same and only one download happens

#### Scenario: Malformed input
- **WHEN** the repository is a URL of another host, or the version is a range or `latest`
- **THEN** the response is 400 `urn:stube:problem:validation` naming the field, and nothing is contacted

#### Scenario: Too many at once
- **WHEN** five versions wait that were not approved, and another is requested
- **THEN** the response is 409 `urn:stube:problem:conflict`, and discarding one makes room, also for a repeat of the refused request with its `Idempotency-Key`

#### Scenario: GitHub cannot be reached
- **WHEN** GitHub does not answer, or refuses because of too many requests
- **THEN** the server tries again later a limited number of times, then the state is `failed` with that reason, and running modules are not affected

### Requirement: Refuse what cannot be trusted or run

A version SHALL become `ready` only if it passes every check. Otherwise its state SHALL be `failed`, with a reason that the administrator can act on.

#### Scenario: Release can still change
- **WHEN** the release is a draft or not immutable
- **THEN** the version fails, and the reason tells the author which setting to turn on

#### Scenario: Download does not match
- **WHEN** a downloaded file is larger than allowed or its SHA-256 differs from the one GitHub reports
- **THEN** the version fails and nothing of it is kept

#### Scenario: Version does not match
- **WHEN** `module.toml` names another version than the release
- **THEN** the version fails

#### Scenario: Hostile ID
- **WHEN** `module.toml` has an ID that is not a valid module ID, such as a path
- **THEN** the version fails, and nothing was written outside the server's own storage for it

#### Scenario: Server ends during the check
- **WHEN** the server ends while it checks a version and starts again
- **THEN** the version is `failed`, is not checked again by itself, and can be discarded

#### Scenario: Component cannot run here
- **WHEN** the component needs another contract version, or imports network, files or environment
- **THEN** the version fails and the reason names what does not fit

#### Scenario: ID is taken
- **WHEN** the module has the ID of a built-in module or of one in the operator's folder
- **THEN** the version fails

#### Scenario: Another publisher
- **WHEN** a module with that ID was approved before from another repository, also one that has since been deleted and created again under the same name
- **THEN** the version fails, so that new code cannot take over the records of the old module

### Requirement: Review before approval

The administrator SHALL see what a version can do before approving it, and SHALL approve exactly what they saw.

#### Scenario: First version
- **WHEN** a version is `ready`
- **THEN** the page shows its name, repository, version and SHA-256, and each action with its title, its description, whether it reads, changes or deletes, and whether it asks every time

#### Scenario: Later version
- **WHEN** another version of the module was approved before, also if it was stopped since
- **THEN** the page marks actions that are new, gone, or may do more than in the version approved last

#### Scenario: The version that runs would be deleted
- **WHEN** approving this version deletes the one that runs now, because another one was approved after that
- **THEN** the page says so, and how to avoid it

#### Scenario: Data exists already
- **WHEN** a household has already made a choice for a module with this ID, and no version was ever approved here
- **THEN** the page says that the module will be able to use the records kept under that ID, and approving turns the module off in every such household

#### Scenario: Approve
- **WHEN** the administrator approves with the SHA-256 that was shown
- **THEN** the version is `approved`, the page says that it starts with the next restart, and the audit log names the account, repository, version and SHA-256

#### Scenario: Something else was reviewed
- **WHEN** the approval carries another SHA-256, or the version is neither ready nor kept from an earlier approval
- **THEN** the response is 409 `urn:stube:problem:conflict` and nothing changes

#### Scenario: Two publishers wait for one ID
- **WHEN** versions with the same ID from two repositories are ready, one is approved, and then the other
- **THEN** the second approval is refused with 409 `urn:stube:problem:conflict` and the first stays approved

#### Scenario: Approval is repeated
- **WHEN** the approval is sent again with the same `Idempotency-Key`
- **THEN** the answer is the same and the audit log has one entry

#### Scenario: Decline
- **WHEN** the administrator discards a version that is not approved
- **THEN** its files are deleted and the approved version keeps running

### Requirement: Run approved versions without GitHub

The server SHALL load the approved versions at startup from its own copy. A new module SHALL stay off in every household until a manager turns it on.

#### Scenario: Restart right after a change
- **WHEN** the administrator approves or stops a version and the server restarts at once
- **THEN** it answers requests only with what is approved

#### Scenario: Restart without internet
- **WHEN** the server restarts and cannot reach GitHub
- **THEN** every approved module runs

#### Scenario: First start
- **WHEN** a newly approved module has started
- **THEN** it is off in every household, and a household manager can turn it on

#### Scenario: Update
- **WHEN** a newer version was approved and the server restarts
- **THEN** households that had the module on use the new version with their existing records

#### Scenario: Assistant that was allowed to act unasked
- **WHEN** a member allowed an assistant to make changes without asking, and an action deletes in the newly approved version but did not before
- **THEN** the assistant asks the member before every such call, also if the member confirmed the assistant again before the restart

#### Scenario: Database starts late
- **WHEN** the server starts before its database and the database has approved versions
- **THEN** the server never serves households without them: it starts again once the database answers

#### Scenario: Damaged package
- **WHEN** a stored file no longer has the approved SHA-256
- **THEN** the server leaves that module out, starts everything else, and the page shows the reason

#### Scenario: Restore
- **WHEN** the operator restores a backup on a new machine without reaching GitHub
- **THEN** the approved modules run after the first start, and no version runs that the restored database does not approve, even if the data folder is newer

#### Scenario: Settings for a module that does not run
- **WHEN** the configuration has a section for an installed module that is stopped or switched off
- **THEN** the server starts, and it still refuses a section whose ID nobody knows

#### Scenario: Recovery link
- **WHEN** an approval waits for a restart and the operator runs `stube admin recovery-link`
- **THEN** the command works as before

### Requirement: Go back or stop

The administrator SHALL be able to return to the version approved before, or stop a module, without a download and without losing records.

#### Scenario: Go back
- **WHEN** the administrator approves the previous version again and restarts
- **THEN** it runs with the existing records

#### Scenario: Stop
- **WHEN** the administrator stops a module and restarts
- **THEN** its routes and tools are gone, its records remain, and the page says that households cannot open or export them until the module runs again

#### Scenario: Stop a bad update
- **WHEN** version 1.1 replaced 1.0, the administrator stops 1.1, and then approves 1.0 again
- **THEN** 1.0 runs after a restart without a download

#### Scenario: Start again
- **WHEN** the administrator approves the stopped version again and restarts
- **THEN** the households that had it on can use and export their records

### Requirement: Authors check and publish with Stube's actions
Stube SHALL offer authors GitHub actions that decide with the check of the server whether a module can run, and that publish only what a server accepts. The author's build SHALL NOT need a token that can change the repository.

#### Scenario: Module that cannot run
- **WHEN** the actions run for a module that the current server would refuse
- **THEN** the workflow fails with the server's reason, and nothing is published

#### Scenario: Version tag
- **WHEN** they run for the tag `v` with the version in `module.toml`, in a repository with immutable releases
- **THEN** they publish both files under the names that a server fetches

#### Scenario: Releases that can change
- **WHEN** the repository does not have immutable releases
- **THEN** they delete the release again and say which setting to turn on

#### Scenario: No answer about the release
- **WHEN** GitHub does not say whether the release is locked
- **THEN** the release stays, the workflow fails, and it says what to check
