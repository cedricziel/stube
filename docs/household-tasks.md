# Shop together

Sign in to the same household on each phone and open **Tasks** in the web app. Everyone in the household except guests can read and change the list.

1. Enter **Milk** in **Item** and tap **Add**. Wait for Milk to appear.
2. On the other phone, open **Tasks** or tap **Refresh**. Tap **Buy** beside Milk when you put it in the basket. Look for **Bought**.
3. On the first phone, come back to the tab or tap **Refresh** to confirm the purchase. Tap **Undo** to correct a mistake. Bought items stay on the list.

The list doesn’t update continuously. If a change is uncertain, use **Retry** in the same tab so the request keeps its original key. If someone else changed the item, check the refreshed list before acting again. If refresh fails, reconnect and tap **Refresh** before relying on the list.

## Synthetic check

Run `pnpm exec vitest run --project tasks` with the workspace dependencies and Playwright Chromium installed. In a 360 × 740 Chromium viewport, two mounted sessions with distinct test accounts shared a simulated list. Alex added Milk, Sam marked it bought and Alex saw **Undo** after refreshing. Separate tests exercised a lost reply and denied access. This check uses synthetic responses. Physical phones and a live household remain unverified.
