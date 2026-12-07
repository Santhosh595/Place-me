"use client";

import { useEffect, useId, useRef, useState } from "react";
import { usePathname } from "next/navigation";
import { Question, X } from "@phosphor-icons/react";
import { pageHelpFor } from "@/lib/page-help";
import { cn } from "@/lib/utils";

/**
 * The `( ? )` button: explains why the current page exists, what you can do
 * there, and what it honestly refuses to do.
 *
 * Lives in the shell (fixed, bottom-right) rather than in PageHeader so
 * every route gets help — including sub-pages and pages without headers.
 * Content is keyed by pathname in `lib/page-help.ts`; unknown routes fall
 * back to their section (longest prefix) and finally to nothing rendered.
 *
 * Accessibility: real <button> with aria-expanded/label, Esc closes and
 * returns focus, focus moves into the panel on open, light focus trap
 * while open, and it is at least 44px on touch screens.
 */
export function PageHelpButton() {
  const pathname = usePathname();
  const help = pageHelpFor(pathname);
  const [open, setOpen] = useState(false);
  const buttonRef = useRef<HTMLButtonElement>(null);
  const panelRef = useRef<HTMLDivElement>(null);
  const closeRef = useRef<HTMLButtonElement>(null);
  const panelId = useId();

  // Close on navigation: help describes the previous page otherwise.
  useEffect(() => {
    setOpen(false);
  }, [pathname]);

  useEffect(() => {
    if (!open) return;
    const timer = window.setTimeout(() => closeRef.current?.focus(), 30);
    function onKey(event: KeyboardEvent) {
      if (event.key === "Escape") {
        setOpen(false);
        window.setTimeout(() => buttonRef.current?.focus(), 0);
        return;
      }
      if (event.key !== "Tab" || !panelRef.current) return;
      const focusable = panelRef.current.querySelectorAll<HTMLElement>(
        'a[href], button:not([disabled]), [tabindex]:not([tabindex="-1"])',
      );
      if (focusable.length === 0) return;
      const first = focusable[0];
      const last = focusable[focusable.length - 1];
      if (event.shiftKey && document.activeElement === first) {
        event.preventDefault();
        last.focus();
      } else if (!event.shiftKey && document.activeElement === last) {
        event.preventDefault();
        first.focus();
      }
    }
    window.addEventListener("keydown", onKey);
    return () => {
      window.clearTimeout(timer);
      window.removeEventListener("keydown", onKey);
    };
  }, [open]);

  if (!help) return null;

  return (
    <>
      <button
        ref={buttonRef}
        type="button"
        onClick={() => setOpen((v) => !v)}
        aria-expanded={open}
        aria-controls={panelId}
        aria-label="What is this page for?"
        title="What is this page for?"
        className={cn(
          "safe-help fixed bottom-4 right-4 z-40 grid h-11 w-11 place-items-center border transition-colors sm:bottom-5 sm:right-5",
          open
            ? "border-accent bg-accent text-accent-ink"
            : "border-line-strong bg-surface text-ink-2 shadow-[0_10px_30px_rgba(0,0,0,0.3)] hover:border-accent hover:text-ink",
        )}
      >
        {open ? (
          <X size={17} weight="bold" aria-hidden />
        ) : (
          <Question size={17} weight="bold" aria-hidden />
        )}
      </button>

      {open ? (
        <div
          id={panelId}
          ref={panelRef}
          role="dialog"
          aria-modal="false"
          aria-label="About this page"
          className="safe-help-panel fixed bottom-[4.75rem] right-4 z-40 flex max-h-[min(70dvh,560px)] w-[min(92vw,380px)] flex-col border border-line-strong bg-surface shadow-[0_24px_60px_rgba(0,0,0,0.45)] sm:bottom-20 sm:right-5"
        >
          <div className="flex items-start justify-between gap-3 border-b border-line px-4 py-3">
            <p className="font-mono text-[10px] uppercase leading-relaxed tracking-[0.16em] text-ink-3">
              About this page
            </p>
            <button
              ref={closeRef}
              type="button"
              onClick={() => {
                setOpen(false);
                window.setTimeout(() => buttonRef.current?.focus(), 0);
              }}
              aria-label="Close help"
              className="grid h-11 w-11 shrink-0 place-items-center text-ink-3 transition-colors hover:text-ink"
            >
              <X size={15} weight="bold" aria-hidden />
            </button>
          </div>

          <div className="min-h-0 overflow-y-auto px-4 py-4">
            <p className="text-[13px] leading-relaxed text-ink">{help.purpose}</p>

            <p className="gutter mb-2 mt-5">What you can do here</p>
            <ul className="flex flex-col gap-2">
              {help.actions.map((action) => (
                <li key={action} className="flex gap-2 text-[12.5px] leading-relaxed text-ink-2">
                  <span aria-hidden className="mt-[7px] h-1 w-1 shrink-0 bg-accent" />
                  <span>{action}</span>
                </li>
              ))}
            </ul>

            {help.limits?.length ? (
              <>
                <p className="gutter mb-2 mt-5">Honest limits</p>
                <ul className="flex flex-col gap-2">
                  {help.limits.map((limit) => (
                    <li key={limit} className="flex gap-2 text-[12.5px] leading-relaxed text-ink-3">
                      <span aria-hidden className="mt-[7px] h-1 w-1 shrink-0 bg-ink-3" />
                      <span>{limit}</span>
                    </li>
                  ))}
                </ul>
              </>
            ) : null}
          </div>
        </div>
      ) : null}
    </>
  );
}
