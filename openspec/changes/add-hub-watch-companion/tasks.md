# Tasks

Ship one group per PR. Start each task with the named failing test. Record simulator and paired hardware evidence separately in #2618.

## 1a. Let the paired Watch request a shared list from Hub

- [x] 1a.1 Start with `lockedPhoneLoadsSharedList` and `oldHouseholdReplyIsDiscarded`. Read all pages with the generated client, preserve list identity across rename, reject non-shared selections and discard expired replies.
- [x] 1a.2 Start with `paired Watch refreshes without mounting Tasks`. Connect the iOS method channel to Hub's active session and clear it when Hub leaves the household.
- [ ] 1a.3 Run the focused Flutter tests, verify and applicable CI. A simulated channel request proves only the phone side.

## 1b. Read a shared list with the phone locked

- [x] 1b.1 Start with `lockedPhoneLoadsSharedList`. Add the Debug Watch target and WatchConnectivity bridge, show shared lists and items and preserve selection across rename.
- [ ] 1b.2 Run `lockedPhoneLoadsSharedList` on a physical pair. Refresh a partner's addition with Hub backgrounded and the phone locked.
- [ ] 1b.3 Start with `oldHouseholdReplyIsDiscarded` and `disconnectedListExpires`. Cover sign-out, switch, unpairing, ACL reset, denied reads, private lists, expiry and recovery. Update stube-ui and ui-components for native Watch controls.
- [ ] 1b.4 Run bridge and Watch tests, check large text and VoiceOver, run verify and pass applicable CI before proceeding.

## 1c. Sign and embed the Watch app with Hub

- [x] 1c.1 Start with `test_hub_watch_release_signing`. Include the Watch product and profile in Release, select both profiles in Fastlane and check the SDK on signing runners.
- [x] 1c.2 Start with `test_watch_distribution_identity`. Reject missing or mismatched companions in the exported IPA before upload.
- [x] 1c.3 Verify read-only profile retrieval and a signed archive without uploading. On the MacBook Air, `fastlane ios general` exported the IPA at `7b38fd87f`. Both app signatures, embedded profiles, entitlements and the companion association passed inspection.
- [ ] 1c.4 Run signing tests, spec-check, verify and applicable CI.

## 1d. Restore shared lists on the Watch

- [x] 1d.1 Start with `weeklyRows`. Include paged weekly tasks, changed due dates and denied reads in the phone bridge.
- [x] 1d.2 Start with `wristResume`. Show weekly rows, handle wake and reauthorization, and let the Crown scroll the first loaded page without touch.
- [ ] 1d.3 Run focused Flutter and Swift tests, verify and CI. Check the TestFlight build on hardware with a long list and a weekly-only list.

## 1e. Browse shared lists and identify the installed Watch build

- [x] 1e.1 Start with `installedWatchBuild`. Show the local version and build beneath the list even without a phone connection.
- [x] 1e.2 Start with `weeklyRows`. Distinguish an older phone reply missing weekly data from an authorized empty list.
- [x] 1e.3 Start with `switchToChores` and `mixedList`. Separate directory and detail, guard list identity and group rows.
- [ ] 1e.4 Run Watch tests, build the embedded target and run verify and applicable CI.

## 1f. Read the Watch in German

- [x] 1f.1 Start with `test_watch_texts_are_german`. Translate every text, message and VoiceOver hint without "du" or "Sie", and name the first two lists as Hub does.
- [x] 1f.2 Start with `test_watch_target_carries_german`. Put the German file in the Watch target.
- [ ] 1f.3 Compile the Watch target for release and compare the texts Xcode exports with the German file. Check wrapping at large text on hardware.

## 2. Finish shopping on the Watch

- [x] 2.1 Start with `confirmedMilkAppearsOnce`. Add text and system dictation, cancellation, confirmation and same-key retry after a lost reply. Test denied adds.
- [x] 2.2 Start with `checkAndUndoRespectRevision`. Implement check and undo, testing disconnected, denied, conflicting and retried actions.
- [ ] 2.2a Compare check and undo with a second shopper's refreshed web view on a paired Watch.
- [ ] 2.3 Run Shopping parity and paired device tests, verify and applicable CI.

## 3. Complete due chores

- [x] 3.1 Start with `assignedChoresAcrossPages`. Show due and overdue assignments, excluding unassigned, private and inaccessible entries.
- [x] 3.2 Start with `lostCompletionAdvancesOnce`. Complete the displayed date, test denial and conflict and check the next date on refresh.
- [ ] 3.3 Compare the next date across clients. Run Tasks parity and paired device tests, verify and applicable CI.

## 4. Check Today

- [x] 4.1 Start with `nextVisibleOccurrenceToday`. Handle recurrence, hidden calendars, local midnight and daylight saving. Link due work to Tasks and refresh after completion.
- [x] 4.2 Start with `deniedSectionClearsIndependently`. Cover partial failures, empty days and late replies. Document pairing and recovery in the household guide.
- [ ] 4.3 Run Calendar parity and Watch tests, the stube-ui visual review and physical locked-phone journey. Record REST, MCP, web, Hub and Watch results including denied variants in #2618. Run verify and pass all applicable required CI checks.

## 5. Glance at the last shared list

- [x] 5.1 Start with `faceCountExpires` and `accessLost`. Publish only a confirmed count and deadline and clear on invalidation.
- [x] 5.2 Start with `test_complication_distribution`. Embed the circular complication, configure Match and verify the signed product.
- [ ] 5.3 Run Mac tests, unsigned watchOS build, spec-check, verify and CI. Check privacy and launch on a provisioned pair in #2618.

## 6. Show fewer loading views

- [x] 6.1 Keep the pages read in the last five minutes while the app is open and refresh them in place. Prove with `visitedListOpensWithItsRows`, `visitedListExpires`, `visitedListsGoWithAccess`, `tapDuringARefreshCounts` and `shortInterruptionKeepsTheRows`. Start independent reads in Hub together, proved by `reads the two parts of a list at the same time`.
- [ ] 6.2 Check on a paired Watch that moving between lists and Today shows rows at once, and that raising the wrist does not flash **Offline**. Record the result in #2618.
