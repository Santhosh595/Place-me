"use client";

import { useEffect, useState } from "react";
import { cn } from "@/lib/utils";

/**
 * Local wall clock for the dashboard.
 *
 * It starts empty and fills on the client so a server render in another
 * timezone cannot flash the wrong time. Seconds tick only while mounted.
 */
export function Clock({ className }: { className?: string }) {
  const [now, setNow] = useState<Date | null>(null);

  useEffect(() => {
    setNow(new Date());
    const timer = window.setInterval(() => setNow(new Date()), 1000);
    return () => window.clearInterval(timer);
  }, []);

  const time = now
    ? new Intl.DateTimeFormat(undefined, {
        hour: "2-digit",
        minute: "2-digit",
        second: "2-digit",
        hour12: false,
      }).format(now)
    : "--:--:--";
  const date = now
    ? new Intl.DateTimeFormat(undefined, {
        weekday: "short",
        day: "numeric",
        month: "short",
      }).format(now)
    : "local time";

  return (
    <div className={cn("min-w-0", className)} aria-label={`Local time ${time} on ${date}`}>
      <div className="mono-num text-[20px] leading-none tracking-[-0.03em] text-ink tabular-nums">
        {time}
      </div>
      <p className="mt-1.5 font-mono text-[9px] uppercase tracking-[0.14em] text-ink-3">
        {date}
      </p>
    </div>
  );
}
