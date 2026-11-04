import type { ReactNode } from "react";
import { cn } from "@/lib/utils";

export function PageHeader({
  eyebrow,
  title,
  lede,
  aside,
  className,
}: {
  eyebrow: string;
  title: ReactNode;
  lede?: string;
  aside?: ReactNode;
  className?: string;
}) {
  return (
    <header
      className={cn(
        "grid grid-cols-1 gap-x-6 gap-y-5 border-b border-line pb-8 lg:grid-cols-[minmax(0,1fr)_auto] lg:items-end",
        className,
      )}
    >
      <div className="order-1 min-w-0">
        <p className="gutter">{eyebrow}</p>
        <h1 className="mt-4 max-w-[18ch] text-[clamp(2.1rem,5vw,3.6rem)] font-semibold leading-[0.98] tracking-[-0.045em] text-ink">
          {title}
        </h1>
      </div>
      {lede ? (
        <p className="order-2 max-w-[62ch] text-[14px] leading-relaxed text-ink-2 lg:order-3 lg:col-span-2">
          {lede}
        </p>
      ) : null}
      {aside ? <div className="order-3 shrink-0 lg:order-2">{aside}</div> : null}
    </header>
  );
}
