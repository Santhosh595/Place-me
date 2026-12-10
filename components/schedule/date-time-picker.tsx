"use client";

import { X } from "@phosphor-icons/react";
import { Input } from "@/components/ui/form";
import { cn } from "@/lib/utils";

/**
 * The one date+time picker for the Schedule page.
 *
 * A single `datetime-local` control (native picker on every platform)
 * plus an explicit Clear — instead of separate date/time fields or a
 * hand-rolled calendar popover competing with the month grid beside it.
 * Value is the local `YYYY-MM-DDTHH:mm` string the API expects to be
 * converted with `new Date(value).toISOString()` by the caller.
 */
export function DateTimePicker({
  label,
  value,
  onChange,
  hint,
  className,
}: {
  label: string;
  value: string;
  onChange: (value: string) => void;
  hint?: string;
  className?: string;
}) {
  return (
    <div className={cn("flex min-w-0 flex-col gap-1.5", className)}>
      <span className="font-mono text-[9.5px] uppercase tracking-[0.14em] text-ink-3">{label}</span>
      <div className="flex items-center gap-2">
        <Input
          type="datetime-local"
          value={value}
          onChange={(event) => onChange(event.target.value)}
          aria-label={label}
          className="min-w-0 flex-1"
        />
        {value ? (
          <button
            type="button"
            onClick={() => onChange("")}
            aria-label={`Clear ${label}`}
            className="grid h-9 w-9 shrink-0 place-items-center border border-line text-ink-3 transition-colors hover:border-line-strong hover:text-ink"
          >
            <X size={13} aria-hidden />
          </button>
        ) : null}
      </div>
      {hint ? <span className="text-[10.5px] leading-relaxed text-ink-3">{hint}</span> : null}
    </div>
  );
}
