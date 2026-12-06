import Link from "next/link";
import type { ComponentProps, ReactNode } from "react";
import { ArrowUpRight, WarningCircle } from "@phosphor-icons/react/dist/ssr";
import { cn } from "@/lib/utils";

/* ------------------------------------------------------------------ button */

type ButtonVariant = "primary" | "outline" | "quiet";

const buttonBase =
  "inline-flex h-11 sm:h-9 items-center justify-center gap-2 whitespace-nowrap border px-3.5 font-mono text-[11px] uppercase tracking-[0.12em] transition-colors duration-200 disabled:pointer-events-none disabled:opacity-40";

const buttonVariants: Record<ButtonVariant, string> = {
  primary:
    "border-accent bg-accent text-accent-ink hover:bg-accent/90 active:translate-y-px",
  outline:
    "border-line-strong bg-transparent text-ink hover:border-accent hover:bg-surface active:translate-y-px",
  quiet:
    "border-transparent bg-transparent text-ink-2 hover:bg-surface hover:text-ink active:translate-y-px",
};

export function Button({
  variant = "outline",
  className,
  ...props
}: ComponentProps<"button"> & { variant?: ButtonVariant }) {
  return (
    <button type="button" className={cn(buttonBase, buttonVariants[variant], className)} {...props} />
  );
}

export function ButtonLink({
  variant = "outline",
  className,
  ...props
}: ComponentProps<typeof Link> & { variant?: ButtonVariant }) {
  return <Link className={cn(buttonBase, buttonVariants[variant], className)} {...props} />;
}

/* ------------------------------------------------------------------- panel */

export function Panel({
  children,
  className,
  as: Tag = "section",
  id,
  ["data-sources"]: dataSources,
  ["data-diagram"]: dataDiagram,
  ["data-animation"]: dataAnimation,
}: {
  children: ReactNode;
  className?: string;
  as?: "section" | "div" | "article" | "aside";
  id?: string;
  "data-sources"?: string;
  "data-diagram"?: string;
  "data-animation"?: string;
}) {
  return (
    <Tag
      id={id}
      data-sources={dataSources}
      data-diagram={dataDiagram}
      data-animation={dataAnimation}
      className={cn("min-w-0 border border-line bg-surface/80 backdrop-blur-[2px]", className)}
    >
      {children}
    </Tag>
  );
}

export function PanelHead({
  label,
  action,
  className,
}: {
  label: string;
  action?: ReactNode;
  className?: string;
}) {
  return (
    <div
      className={cn(
        "flex items-center justify-between gap-4 border-b border-line px-4 py-3",
        className,
      )}
    >
      <span className="gutter">{label}</span>
      {action}
    </div>
  );
}

/* -------------------------------------------------------------------- text */

export function Gutter({ children, className }: { children: ReactNode; className?: string }) {
  return <p className={cn("gutter", className)}>{children}</p>;
}

export function Stat({
  value,
  label,
  hint,
  className,
}: {
  value: ReactNode;
  label: string;
  hint?: string;
  className?: string;
}) {
  return (
    <div className={cn("min-w-0", className)}>
      <div className="mono-num text-[30px] leading-none tracking-[-0.03em] text-ink">{value}</div>
      <div className="mt-2 font-mono text-[10px] uppercase tracking-[0.16em] text-ink-3">{label}</div>
      {hint ? <p className="mt-2 max-w-[34ch] text-[12px] leading-relaxed text-ink-2">{hint}</p> : null}
    </div>
  );
}

export function Badge({
  children,
  tone = "line",
  className,
}: {
  children: ReactNode;
  tone?: "line" | "solid" | "quiet";
  className?: string;
}) {
  return (
    <span
      className={cn(
        "inline-flex items-center gap-1.5 whitespace-nowrap border px-2 py-1 font-mono text-[10px] uppercase tracking-[0.14em]",
        tone === "solid" && "border-accent bg-accent text-accent-ink",
        tone === "line" && "border-line-strong text-ink-2",
        tone === "quiet" && "border-transparent text-ink-3",
        className,
      )}
    >
      {children}
    </span>
  );
}

export function ExternalLink({
  href,
  children,
  className,
}: {
  href: string;
  children: ReactNode;
  className?: string;
}) {
  return (
    <a
      href={href}
      target="_blank"
      rel="noreferrer"
      className={cn(
        "inline-flex items-center gap-1 underline decoration-line-strong underline-offset-4 transition-colors hover:decoration-accent",
        className,
      )}
    >
      {children}
      <ArrowUpRight size={12} weight="bold" aria-hidden />
    </a>
  );
}

/* ------------------------------------------------------------------ states */

export function Skeleton({ className }: { className?: string }) {
  return (
    <div
      aria-hidden
      className={cn(
        "animate-pulse border border-line bg-raise/60",
        className,
      )}
    />
  );
}

export function SkeletonRows({ rows = 4 }: { rows?: number }) {
  return (
    <div className="divide-y divide-line" aria-hidden>
      {Array.from({ length: rows }).map((_, i) => (
        <div key={i} className="flex items-center gap-4 px-4 py-4">
          <Skeleton className="h-3 w-10" />
          <Skeleton className="h-3 flex-1" />
          <Skeleton className="h-3 w-16" />
        </div>
      ))}
    </div>
  );
}

export function EmptyState({
  title,
  body,
  action,
}: {
  title: string;
  body: string;
  action?: ReactNode;
}) {
  return (
    <div className="flex flex-col items-start gap-3 px-4 py-10">
      <p className="text-[15px] text-ink">{title}</p>
      <p className="w-full max-w-[52ch] break-words text-[13px] leading-relaxed text-ink-2">{body}</p>
      {action}
    </div>
  );
}

export function ErrorNote({
  title,
  detail,
  action,
}: {
  title: string;
  detail?: string;
  action?: ReactNode;
}) {
  return (
    <div className="flex flex-col items-start gap-3 px-4 py-10">
      <div className="flex items-center gap-2 text-ink">
        <WarningCircle size={16} weight="bold" aria-hidden />
        <p className="text-[15px]">{title}</p>
      </div>
      {detail ? <p className="w-full max-w-[60ch] break-words text-[13px] leading-relaxed text-ink-2">{detail}</p> : null}
      {action}
    </div>
  );
}
