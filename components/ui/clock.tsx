"use client";

import { useEffect, useState } from "react";
import { cn } from "@/lib/utils";

/**
 * Local wall clock for the dashboard.
 *
 * It starts empty and fills on the client so a server render in another
 * timezone cannot flash the wrong time. Seconds tick only while mounted.
 */
export function Clock({ className, big = false }: { className?: string; big?: boolean }) {
  const [now, setNow] = useState<Date | null>(null);

  useEffect(() => {
    setNow(new Date());
    const timer = window.setInterval(() => setNow(new Date()), 1000);
    return () => window.clearInterval(timer);
  }, []);

  const time = now
    ? new Intl.DateTimeFormat("en-IN", {
        timeZone: "Asia/Kolkata",
        hour: "2-digit",
        minute: "2-digit",
        hour12: true,
      }).format(now)
    : "--:--";
  const date = now
    ? new Intl.DateTimeFormat("en-IN", {
        timeZone: "Asia/Kolkata",
        weekday: "short",
        day: "numeric",
        month: "short",
      }).format(now)
    : "Indian time (IST)";

  return (
    <div className={cn("min-w-0", className)} aria-label={`Indian time ${time} on ${date}`}>
      <div
        className={
          big
            ? "mono-num text-[44px] leading-none tracking-[-0.04em] text-ink tabular-nums"
            : "mono-num text-[20px] leading-none tracking-[-0.03em] text-ink tabular-nums"
        }
      >
        {time}
      </div>
      <p className="mt-1.5 font-mono text-[9px] uppercase tracking-[0.14em] text-ink-3">
        {date} · IST
      </p>
    </div>
  );
}
