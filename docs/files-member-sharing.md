# Check who has access to a file or folder

Ask your approved agent to run `core_list_shares` with the file or folder's global ID as `object`. The agent needs read access to both core and Files, and you need permission to share the item.

Look for the person's account ID in `subject` and check the role. Follow `next_cursor` as `cursor` on the same object until it is null. A group or household entry can cover several people. The list shows grants on this item only. A person missing from the list may still have access through a parent folder. Check parent folders separately.
