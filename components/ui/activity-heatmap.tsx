"use client";

import { cn } from "@/lib/utils";

export type HeatmapDay = {
  date: string;
  total: number;
  perSource: [string, number][];
};

function weekdayIndex(date: string): number {
  const [year, month, day] = date.split("-").map(Number);
  const sundayFirst = new Date(Date.UTC(year, month - 1, day)).getUTCDay();
  return (sundayFirst + 6) % 7;
}

/**
 * GitHub-style calendar of recorded activity.
 *
 * The intensity is relative to the busiest day in the window, so a quiet
 * fortnight still shows its shape instead of looking empty. `cellSize` is the
 * only difference between the full Insights grid and the compact overview one.
 */
export function ActivityHeatmap({
  days,
  cellSize = 11,
  gap = 3,
  showWeekdays = true,
  showMonths = true,
  className,
}: {
  days: HeatmapDay[];
  cellSize?: number;
  gap?: number;
  showWeekdays?: boolean;
  showMonths?: boolean;
  className?: string;
}) {
  if (days.length === 0) return null;

  const max = Math.max(1, ...days.map((day) => day.total));
  const lead = weekdayIndex(days[0].date);
  const cells: (HeatmapDay | null)[] = [...Array(lead).fill(null), ...days];
  const weeks: (HeatmapDay | null)[][] = [];
  for (let index = 0; index < cells.length; index += 7) {
    weeks.push(cells.slice(index, index + 7));
  }

  const monthMarks: { index: number; label: string }[] = [];
  let previousMonth = "";
  weeks.forEach((week, index) => {
    const first = week.find(Boolean);
    if (!first) return;
    const month = first.date.slice(0, 7);
    if (month === previousMonth) return;
    previousMonth = month;
    const [year, monthNumber] = month.split("-").map(Number);
    monthMarks.push({
      index,
      label: new Intl.DateTimeFormat("en-US", {
        month: "short",
        timeZone: "UTC",
      }).format(new Date(Date.UTC(year, monthNumber - 1, 1))),
    });
  });

  const monthHeight = showMonths ? cellSize + 8 : 0;

  return (
    <div className={cn("flex gap-2 overflow-x-auto pb-1", className)}>
      {showWeekdays ? (
        <div
          className="grid shrink-0 grid-rows-7 pr-1"
          style={{ gap, marginTop: monthHeight }}
          aria-hidden
        >
          {["Mon", "", "Wed", "", "Fri", "", ""].map((label, index) => (
            <span
              key={index}
              className="font-mono text-[8px] uppercase leading-none tracking-[0.06em] text-ink-3"
              style={{ height: cellSize }}
            >
              {label}
            </span>
          ))}
        </div>
      ) : null}
      <div className="shrink-0">
        {showMonths ? (
          <div
            className="mb-1.5 grid"
            style={{ gap, gridTemplateColumns: `repeat(${weeks.length}, ${cellSize}px)` }}
            aria-hidden
          >
            {monthMarks.map((mark) => (
              <span
                key={mark.index}
                style={{ gridColumnStart: mark.index + 1 }}
                className="whitespace-nowrap font-mono text-[9px] uppercase tracking-[0.08em] text-ink-3"
              >
                {mark.label}
              </span>
            ))}
          </div>
        ) : null}
        <div className="flex" style={{ gap }}>
          {weeks.map((week, weekIndex) => (
            <div key={weekIndex} className="flex shrink-0 flex-col" style={{ gap }}>
              {Array.from({ length: 7 }).map((_, dayIndex) => {
                const cell = week[dayIndex];
                if (!cell) {
                  return (
                    <span
                      key={dayIndex}
                      style={{ width: cellSize, height: cellSize }}
                    />
                  );
                }
                const level =
                  cell.total === 0
                    ? 0
                    : cell.total / max <= 0.25
                      ? 1
                      : cell.total / max <= 0.5
                        ? 2
                        : cell.total / max <= 0.75
                          ? 3
                          : 4;
                return (
                  <span
                    key={cell.date}
                    title={`${cell.date} · ${cell.total}`}
                    aria-hidden
                    className={cn("border border-line/60", `heat-${level}`)}
                    style={{ width: cellSize, height: cellSize }}
                  />
                );
              })}
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}
