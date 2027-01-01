---
description: See, change and remove access.
slug: file-access
---

# Check who has access to a file or folder

## Change a person’s role in Files

On the web or in Stube Hub, select the file or folder and open **Details → Sharing**. On a phone, use the item’s actions to open **Details**. Under the person’s name, choose **Can view** or **Can edit**. The change saves immediately and keeps any expiry. Reopen **Details** to check it.

![Details of the folder Summer trip: under Sharing, Grace can edit and Ada can view](images/files/sharing.png)

When you share a folder, the people who could not see it before get a notification in the web desktop. Each of them can switch these off under **What to notify me about → Shared with you**. Sharing a single file sends no notification.

You need permission to share the item. Only direct grants to listed household members with a current share version have a picker. If someone changed or removed the grant, check the refreshed list before deciding what to do. Changing a direct grant leaves access through parent folders, groups, household grants and links intact.

## Check grants with an agent

Ask your approved agent to run `core_list_shares` with the file or folder's global ID as `object`. The agent needs read access to both core and Files, and you need permission to share the item.

Use `core_list_household_members` to match the person's name to their account ID. Look for that ID in `subject` and check the role. Follow `next_cursor` as `cursor` on the same object until it is null. A group or household entry can cover several people. The list shows grants on this item only. A person missing from the list may still have access through a parent folder. Check parent folders separately.

## Give one person access

Ask your agent to call `core_share` with the file or folder ID as `object`, the person's account ID as `subject`, a `role` of `viewer` or `editor` and a fresh `idempotency_key`. The app needs write access to core and Files. Check both IDs and the role before confirming, even if you allowed unattended writes. Access has no expiry. Sharing a folder includes its contents.

If the app loses the response, retry with the same arguments and key. If a direct grant already exists, Stube keeps it unchanged. Check `core_list_shares` for the current role and expiry.

## Change a person's role

Choose the direct account grant in `core_list_shares`. Ask the agent to call `core_update_share` with its `id`, `object.id` as `object`, `subject`, current `role`, `etag`, a fresh `idempotency_key` and the desired `new_role` of `viewer` or `editor`. Check the grant, account, item and both roles before confirming. The expiry stays the same.

If the grant changed, list it again before deciding whether to proceed. If the response was interrupted, retry with the same arguments and key.

## Remove one person's direct grant

Choose the account entry for the person and item you intend to change. Ask the agent to call `core_unshare` with that entry's `id`, `object.id` as `object`, `subject`, `role`, `etag` and a fresh `idempotency_key`. The app needs write access to core and Files. Check the account, item, role and share ID before confirming. Stube asks even if you allowed unattended writes.

If the grant changed, list it again and review the new details. For an interrupted request, retry the same arguments and key. The result shows whether the account could still view or edit the item at the time of removal. A retry returns that original result. Access through parent folders, groups, household grants and guest links is unchanged.

## Download from a view link

Press **Download** or **Download folder**. Your browser downloads the file or the ZIP itself and shows its progress with its other downloads, so large files work too. If a download stops partway, your browser says so there; press the button again. Safari on an iPhone asks first whether to download, and opens a PDF instead of saving it; go back to return to the shared page.

## Play a recording from a view link

A view link opens in a browser, without an account. To play a video or a recording without loading the whole file first, the page starts a temporary helper in the browser. The helper stores no files, and the page asks the browser to remove it when you leave.

In Firefox, and where the browser does not allow the helper, such as some private windows, a file over 16 MiB is offered for download instead.

<!-- contributors -->

The picture uses synthetic data. To render it again, run this from the repository root:

```sh
make web
GUIDE_SHOTS="$PWD/docs/images" \
  pnpm exec vitest run --project module-host-page-e2e guide-pictures
```

<!-- /contributors -->
