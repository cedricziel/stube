---
description: Add a shopping item to a shared list when stock in a table runs low.
slug: workflows
---

# Add to the shopping list when stock runs low

Workflows is an optional app. It watches the stock of a row in a table and adds an item to a shared shopping list when the stock runs low. It also needs **Tables** and **Tasks**. A household owner or admin turns all three on in web **Admin → Apps** with their switches, or in Hub under **Settings → Modules** with **Turn on**. Open **Workflows** on the web or select **Workflows** in Hub.

## What you need

- A table in Tables with two number fields, called **Decimal** columns there, such as **Stock** and **Minimum**. A text column such as **Item** names each row.
- A row in that table with both numbers filled in, for example Stock 5 and Minimum 2.
- A shared shopping list in Tasks that you can change. If there is no list you can change, the editor says **A shared list is needed in Tasks. Create or share one there, and come back.**

## Set up a rule

Select **New rule** in Workflows.

1. Under **Table**, choose the table. A table without two number fields is listed but cannot be chosen; it says **Needs two number fields.**
2. Under **Row**, choose the row. Type in **Search rows** to find it in a long table. A row is named by its first filled text field, or **Row without a name**.
3. Choose **Stock field** and **Minimum field**. They are number fields, and must be different.
4. Under **Shopping list**, choose the list. The line under its name says who sees it. If it says **Only you can see this list.**, nobody else sees the item you add. Your own private list is not offered.
5. **Item** is filled from the row's name until you type another label. It can have up to 200 characters.

**Review** is always shown before you confirm. It names the fields and row and shows the current numbers, for example **When Stock of Milk falls below Minimum (now 5, minimum 2)**. It says what will happen (**Milk is added to Shopping.**) and who sees that list. If the stock is already below the minimum, it says **The stock is already below the minimum. Raise it to the minimum or more first.** If a number is missing, it says **Fill in both number values in the row first.**

![The editor's review for Milk: When Stock of Milk falls below Minimum (now 5, minimum 2), Milk is added to Shopping, and everyone in the household except guests can see the list.](images/workflows/editor.png)

Select **Turn on rule**. The rule starts on and nothing is added now. If the rule was saved but could not be turned on, the list says **The rule is saved but off.** or asks you to check whether it is on, and offers **Turn on** again.

## What happens and when

When the stock value changes from the minimum or more to below the minimum, Workflows adds exactly one unchecked item with the item label to your chosen list. It adds nothing when you edit the row while the stock stays below the minimum. After the stock is back at the minimum or more, the next fall adds one more item.

The item is in the chosen list, so everyone who can see that list sees it. The review shows who that is before you turn the rule on.

## Switch off, change or delete

The list shows each rule with the table and list it connects, and **On** or **Off**.

- **Turn off** stops later additions. Additions that were already waiting are cancelled. Items already on the list stay. To use it again, select **Turn on**: Workflows reads the table, row and list again and shows the same review before you select **Turn on rule**.
- To change a rule, open **More actions** beside it and choose **Change**. A rule that is on is turned off first, and the question says **To change this rule, it is turned off first. Additions that are still waiting are cancelled.** Select **Turn off and change**, change the choices, then select **Save and turn on** or **Save and leave off**. After turning it on again, later stock falls use the new choices.
- To delete a rule, open **More actions** and choose **Delete**. **Delete rule?** says that waiting additions are cancelled, items on the list stay, and its history is deleted too. Select **Delete rule**. This cannot be undone.

## See what happened

Open **More actions** beside a rule and choose **History**. Each run of the rule is listed with its day and time, newest first.

- **Waiting.** and **Adding now.** mean the run is still in progress.
- **Added to the list.** means the item is on the list.
- **Did not work because of a temporary problem.** means the run failed. It may say **The item may already be on the list.**, or **Nothing was added.**
- **Stopped because access ended or the rule was turned off.** means this run ended for good. An earlier attempt may have added the item; the history then says **The item may already be on the list.**
- **Cancelled because the rule was changed or turned off.** means the rule changed before this run acted.

![The history of Milk: a failed run with a Try again button, and an earlier run that added the item.](images/workflows/history.png)

A failed run with a temporary problem can be tried again with **Try again**. An item that is already on the list is not added twice. If the answer is lost, Workflows says **Could not confirm. Try again: an item is not added twice.** and you can choose **Try again** again. A run that already succeeded cannot be tried again. After the rule is turned off and on again, its older runs can no longer be tried again.

## When a rule stops

A rule stops adding items when you can no longer see its table or list, when **Tables** or **Tasks** is turned off, or when the table or list is gone. Then **Your rules** says **You can no longer see the table or list of this rule.** It shows no rule name, table name, list name, row or value. You can still turn the rule off if it is on, and delete it.

Its old runs show only that they stopped. The times, the safe reason, the item label and every other value are hidden, and **Try again** is not offered. A retry is refused. If you can see the table and list again, turn the rule off if it is on, then on again to make later additions work. A run that stopped cannot be tried again.

## Use Workflows in Stube Hub

**Workflows** in Hub opens the same list, editor and history. Hub needs a version that includes Workflows. If you signed in to Hub before Workflows was turned on, sign out and sign back in once to request access.

## Use an approved assistant

An approved assistant can list your rules, read one, create a rule, change one while it is off, turn it off or on, delete it, read the history of a run and try a failed run again. Turning a rule on asks you to confirm first. It has the same access as you: it sees and changes only your own rules in your household, and it gets the same not-found answer for another member's rule or another household.

## Limits

There is one kind of rule: when the stock of a row falls below its minimum, add one item to a shared shopping list. Workflows cannot run on a schedule, add to a list on any other condition, or do another action. A rule compares two number fields of one row.

<!-- contributors -->

## Render the pictures again

The pictures use synthetic data. To render them again, run `make web`, then this from the repository root:

```sh
GUIDE_SHOTS="$PWD/docs/images" \
  pnpm exec vitest run --project module-host-page-e2e guide-pictures -t workflows
```

<!-- /contributors -->
