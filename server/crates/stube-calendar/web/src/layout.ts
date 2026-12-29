import { lastDay, type Occurrence } from "./month.ts";

/** Minutes of a day by the clock. A day has 24 hours here, whatever the clocks do. */
export const DAY = 24 * 60;
/** The least that an event takes, so that a line of text fits and a finger finds it. */
const LEAST = 30;

const wall = (value: string) => Date.parse(value.slice(0, 19) + "Z");
const minutes = (value: string) =>
  Number(value.slice(11, 13)) * 60 + Number(value.slice(14, 16));

/** Whether an event belongs above the hours: all day, or 24 hours and more by the clock. */
export const isBar = ({ all_day, too_often, start, end }: Occurrence) =>
  all_day || too_often || wall(end) - wall(start) >= DAY * 60_000;

/** Where something lies on the hours of a day, in minutes, and beside what. */
export interface Place {
  top: number;
  height: number;
  lane: number;
  /** How many share the width. */
  lanes: number;
}
export interface Block extends Place {
  event: Occurrence;
  /** It started on an earlier day, or goes on after this one. */
  before: boolean;
  after: boolean;
}

/**
 * The events on the hours of one day, in order of start. Those that overlap in a chain share
 * the width. When they need more than `most` lanes, the last one counts what is not drawn.
 */
export function blocks(events: Occurrence[], day: string, most: number) {
  const found = events
    .filter((event) => !isBar(event))
    .map((event) => {
      const before = event.start.slice(0, 10) < day;
      const from = before ? 0 : minutes(event.start);
      const to = event.end.slice(0, 10) > day ? DAY : minutes(event.end);
      const top = Math.min(from, DAY - LEAST);
      const height = Math.max(to - top, LEAST);
      return { event, top, height, before, after: lastDay(event) > day };
    })
    .sort(
      (a, b) =>
        a.top - b.top ||
        Date.parse(a.event.start) - Date.parse(b.event.start) ||
        b.height - a.height,
    );
  const drawn: Block[] = [];
  const more: (Place & { held: Occurrence[] })[] = [];
  let group: Omit<Block, "lanes">[] = [];
  /** Where each lane of the group is free again. */
  let ends: number[] = [];

  function close() {
    const lanes = Math.min(ends.length, most);
    const fits = ends.length <= most;
    const shown = group.filter(({ lane }) => fits || lane < most - 1);
    const rest = group.filter((block) => !shown.includes(block));
    drawn.push(...shown.map((block) => ({ ...block, lanes })));
    if (rest.length) {
      const top = Math.min(...rest.map(({ top }) => top));
      const end = Math.max(...rest.map(({ top, height }) => top + height));
      const held = rest.map(({ event }) => event);
      more.push({ top, height: end - top, lane: most - 1, lanes, held });
    }
    group = [];
    ends = [];
  }

  for (const block of found) {
    if (ends.every((end) => end <= block.top)) close();
    const free = ends.findIndex((end) => end <= block.top);
    const lane = free < 0 ? ends.length : free;
    ends[lane] = block.top + block.height;
    group.push({ ...block, lane });
  }
  close();
  return { blocks: drawn, more };
}

/** A day of an event above the hours. */
export interface Bar {
  event: Occurrence;
  line: number;
  /** On the first day in view: over how many days it lies. 0 on the others. */
  span: number;
  before: boolean;
  after: boolean;
}

/** The events above the hours of these days. After `most` lines, one more counts the rest. */
export function bars(
  events: Map<string, Occurrence[]>,
  days: string[],
  most: number,
) {
  const spans = new Map<Occurrence, { from: number; to: number }>();
  for (const [n, day] of days.entries())
    for (const event of events.get(day) ?? [])
      if (isBar(event))
        spans.set(event, { from: spans.get(event)?.from ?? n, to: n });
  const row = days.map(() => ({ bars: [] as Bar[], more: 0 }));
  /** The last day that each line is taken on. */
  const ends: number[] = [];
  const sorted = [...spans].sort(
    ([, a], [, b]) => a.from - b.from || b.to - a.to,
  );
  for (const [event, { from, to }] of sorted) {
    const free = ends.findIndex((end) => end < from);
    const line = free < 0 ? ends.length : free;
    ends[line] = to;
    for (let n = from; n <= to; n++) {
      const [day, cell] = [days[n], row[n]];
      if (!day || !cell) continue;
      if (line >= most) cell.more++;
      else
        cell.bars.push({
          event,
          line,
          span: n === from ? to - from + 1 : 0,
          before: !event.too_often && event.start.slice(0, 10) < day,
          after: !event.too_often && lastDay(event) > day,
        });
    }
  }
  for (const { bars } of row) bars.sort((a, b) => a.line - b.line);
  return { days: row, lines: Math.min(ends.length, most + 1) };
}
