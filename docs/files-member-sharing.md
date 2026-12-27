# Check who has access to a file or folder

Ask your approved agent to run `core_list_shares` with the file or folder's global ID as `object`. The agent needs read access to both core and Files, and you need permission to share the item.

Use `core_list_household_members` to match the person's name to their account ID. Look for that ID in `subject` and check the role. Follow `next_cursor` as `cursor` on the same object until it is null. A group or household entry can cover several people. The list shows grants on this item only. A person missing from the list may still have access through a parent folder. Check parent folders separately.

## Remove one person's direct grant

Choose the account entry for the person and item you intend to change. Ask the agent to call `core_unshare` with that entry's `id`, `object.id` as `object`, `subject`, `role`, `etag` and a fresh `idempotency_key`. The app needs write access to core and Files. Check the account, item, role and share ID before confirming. Stube asks even if you allowed unattended writes.

If the grant changed, list it again and review the new details. For an interrupted request, retry the same arguments and key. The result shows whether the account could still view or edit the item at the time of removal. A retry returns that original result. Access through parent folders, groups, household grants and guest links is unchanged.
