/**
 * What the list says about who else can see its items (files-web-frame "The list says who else
 * can see an item"). An empty cell reads as "private", so anything not known for sure shows no
 * column at all, or says it is still loading.
 */
import { type ApiAccess, type ModuleContext } from "@stube/sdk";
import {
  type Share,
  allowed,
  linksOfObjects,
  listMembers,
  sharesOfObjects,
} from "@stube/ui";
import type { FileNode, Space } from "./api.ts";

/** One person or the household a share names. */
export interface Who {
  readonly id: string;
  readonly name: string;
  readonly household: boolean;
  /** How far a household share reaches; 0 for one person or group. */
  readonly reach: Reach;
}

/** Nobody of the household as such, its members, or everyone in it, guests included. */
type Reach = 0 | 1 | 2;

export interface RowSharing {
  readonly people: readonly Who[];
  /** A live link lets someone view or edit it. */
  readonly link: boolean;
}

export interface SharedColumnState {
  readonly column: boolean;
  readonly line: string;
  /** Only the rows that have been answered. */
  readonly rows: ReadonlyMap<string, RowSharing>;
}

export const NOTHING_SHARED: SharedColumnState = {
  column: false,
  line: "",
  rows: new Map(),
};

const CHUNK = 100;
const SPACE_LINES: Record<Reach, string> = {
  0: "",
  1: "Household members can see what's in here",
  2: "Everyone at home can see what's in here",
};
const HOUSEHOLD: Record<Reach, string> = {
  0: "",
  1: "Household members",
  2: "Everyone at home",
};

/** What a shared space already gives the household; unsaid, take it for everyone. */
const reachOf = (space: Space | undefined): Reach =>
  space?.kind !== "shared" ? 0 : space.audience === "members" ? 1 : 2;

interface Answer {
  readonly shares: readonly Share[];
  /** Ids with a link that shows them. */
  readonly linked: ReadonlySet<string>;
}

export class SharedColumn {
  #ctx: ModuleContext;
  #onChange: (state: SharedColumnState) => void;
  #leave = new AbortController();
  #folder = "";
  #trail: readonly string[] = [];
  #space: Space | undefined;
  #rows = new Map<string, RowSharing>();
  /** Answered before the last change, shown until asked again. */
  #stale = new Set<string>();
  #asked = new Set<string>();
  #above: Answer | null = null;
  #mayShare = false;
  #mayNot = false;
  #failed = false;
  #names = new Map<string, string>();
  #members: Promise<void> | null = null;
  #visible: readonly string[] = [];
  #order: readonly string[] = [];

  constructor(
    ctx: ModuleContext,
    onChange: (state: SharedColumnState) => void,
  ) {
    this.#ctx = ctx;
    this.#onChange = onChange;
  }

  /**
   * Shows the folder `trail` ends at. `space` is the one the trail's first node is the root of:
   * without it, a share further up could not be seen, so nothing is said.
   */
  open(trail: readonly FileNode[], space: Space | undefined): void {
    const folder = trail.at(-1)?.id ?? "";
    this.#leave.abort();
    this.#leave = new AbortController();
    if (folder !== this.#folder) {
      this.#rows = new Map();
      this.#above = null;
      this.#mayShare = false;
      this.#mayNot = false;
    }
    this.#folder = folder;
    this.#trail = trail.map((node) => node.id);
    this.#space = space;
    this.#stale = new Set(this.#rows.keys());
    this.#asked = new Set();
    this.#failed = false;
    this.#publish();
    if (space) void this.#readAbove(space, this.#leave.signal);
  }

  /** Reads again after sharing changed. */
  refresh(trail: readonly FileNode[]): void {
    this.open(trail, this.#space);
  }

  close(): void {
    this.#leave.abort();
  }

  /** The rows in view, within all the rows in the order shown. */
  need(visible: readonly string[], order: readonly string[]): void {
    this.#visible = visible;
    this.#order = order;
    if (!this.#mayShare || this.#failed) return;
    for (const id of visible) {
      if (this.#known(id)) continue;
      const start = Math.floor(order.indexOf(id) / CHUNK) * CHUNK;
      const chunk = order
        .slice(Math.max(0, start), Math.max(0, start) + CHUNK)
        .filter((other) => !this.#known(other));
      for (const other of chunk) this.#asked.add(other);
      if (chunk.length > 0) void this.#readRows(chunk, this.#leave.signal);
    }
  }

  #known(id: string): boolean {
    return this.#asked.has(id) || (this.#rows.has(id) && !this.#stale.has(id));
  }

  get #api(): ApiAccess {
    return this.#ctx.api;
  }

  async #ask(ids: readonly string[], signal: AbortSignal): Promise<Answer> {
    const [shares, links] = await Promise.all([
      sharesOfObjects(this.#api, ids, signal),
      linksOfObjects(this.#api, ids, signal),
    ]);
    await this.#name(shares, signal);
    return {
      shares,
      // An upload link takes files and shows nobody anything.
      linked: new Set(
        links.filter((l) => l.role !== "uploader").map((l) => l.object.id),
      ),
    };
  }

  async #readAbove(space: Space, signal: AbortSignal): Promise<void> {
    const trail = this.#trail;
    const own = AbortSignal.any([this.#ctx.signal, signal]);
    try {
      // Sharing is inherited downward: who may share the root may share all below it.
      if (!(await allowed(this.#api, "share", space.root, own))) {
        this.#mayShare = false;
        this.#mayNot = true;
        this.#rows = new Map();
        this.#above = null;
        this.#publish();
        return;
      }
      const answers: Answer[] = [];
      for (let at = 0; at < trail.length; at += CHUNK)
        answers.push(await this.#ask(trail.slice(at, at + CHUNK), own));
      if (signal.aborted) return;
      this.#above = {
        shares: answers.flatMap((a) => a.shares),
        linked: new Set(answers.flatMap((a) => [...a.linked])),
      };
      this.#mayShare = true;
      this.#mayNot = false;
      this.#publish();
      this.need(this.#visible, this.#order);
    } catch (error) {
      this.#fail(error, signal);
    }
  }

  async #readRows(
    ids: readonly string[],
    signal: AbortSignal,
  ): Promise<void> {
    try {
      const answer = await this.#ask(
        ids,
        AbortSignal.any([this.#ctx.signal, signal]),
      );
      if (signal.aborted) return;
      for (const id of ids) {
        this.#stale.delete(id);
        this.#rows.set(id, {
          people: this.#people(answer.shares.filter((s) => s.object.id === id)),
          link: answer.linked.has(id),
        });
      }
      this.#publish();
    } catch (error) {
      this.#fail(error, signal);
    }
  }

  #fail(error: unknown, signal: AbortSignal): void {
    if (signal.aborted || this.#ctx.signal.aborted) return;
    console.error(error);
    this.#failed = true;
    this.#publish();
  }

  /** Names for the shares' subjects; one that cannot be had stays "Someone". */
  async #name(shares: readonly Share[], signal: AbortSignal): Promise<void> {
    if (shares.length === 0) return;
    // Read once for the window: leaving the folder that asked first must not end it.
    this.#members ??= listMembers(this.#api, this.#ctx.signal).then(
      (members) => {
        for (const m of members) this.#names.set(m.id, m.display_name);
      },
      (error: unknown) => {
        this.#members = null;
        if (!this.#ctx.signal.aborted) console.error(error);
      },
    );
    await this.#members;
    if (signal.aborted) return;
    const unknown = shares.flatMap((s) =>
      s.subject &&
      s.subject !== this.#ctx.session.householdId &&
      !this.#names.has(s.subject)
        ? [s.subject]
        : [],
    );
    if (unknown.length === 0) return;
    try {
      for (const ref of await this.#ctx.objects.resolve([...new Set(unknown)]))
        if (ref.title) this.#names.set(ref.id, ref.title);
    } catch (error) {
      console.error(error);
    }
  }

  /**
   * Who `shares` name, each once, the household first; the caller is left out. Of two household
   * shares the wider one counts.
   */
  #people(shares: readonly Share[]): Who[] {
    const found = new Map<string, Who>();
    for (const { subject, audience } of shares) {
      if (!subject || subject === this.#ctx.session.accountId) continue;
      const household = subject === this.#ctx.session.householdId;
      const reach: Reach = !household ? 0 : audience === "members" ? 1 : 2;
      if ((found.get(subject)?.reach ?? 0) > reach) continue;
      found.set(subject, {
        id: subject,
        household,
        reach,
        name: household
          ? HOUSEHOLD[reach]
          : (this.#names.get(subject) ?? "Someone"),
      });
    }
    return [...found.values()].sort(
      (a, b) => Number(b.household) - Number(a.household),
    );
  }

  #line(): string {
    // A line that leaves something out looks complete: none until the check said no or the
    // first read answered, and none after a failure.
    if (this.#failed || (!this.#mayNot && !this.#above)) return "";
    const space = reachOf(this.#space);
    const said = space === 0 ? [] : [SPACE_LINES[space]];
    const above = this.#above;
    if (above) {
      // The space's line has said a household share that reaches no further than it does.
      const [first, ...rest] = this.#people(above.shares).filter(
        (who) => !who.household || who.reach > space,
      );
      if (first) {
        const name = first.household
          ? first.name.charAt(0).toLowerCase() + first.name.slice(1)
          : first.name;
        const others =
          rest.length === 0
            ? ""
            : ` and ${String(rest.length)} ${rest.length === 1 ? "other" : "others"}`;
        said.push(
          `${space === 0 ? "Everything in here is" : "Also"} shared with ${name}${others}`,
        );
      }
      if (above.linked.size > 0)
        said.push(
          said.length > 0
            ? "Anyone with the link can see it"
            : "Anyone with the link can see what's in here",
        );
    }
    return said.join(". ");
  }

  #publish(): void {
    const column = this.#mayShare && !this.#failed;
    // What the line below the list says is not said again on the rows.
    const above = this.#people(this.#above?.shares ?? []);
    const inherited = new Set(above.map((who) => who.id));
    const household = Math.max(
      reachOf(this.#space),
      ...above.map((who) => who.reach),
    );
    const rows = new Map(
      [...this.#rows].map(([id, row]) => [
        id,
        {
          ...row,
          people: row.people.filter((who) =>
            who.household ? who.reach > household : !inherited.has(who.id),
          ),
        },
      ]),
    );
    this.#onChange({ column, line: this.#line(), rows });
  }
}
