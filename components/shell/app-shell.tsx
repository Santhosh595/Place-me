"use client";

import Link from "next/link";
import { usePathname } from "next/navigation";
import { AnimatePresence, motion } from "motion/react";
import { useEffect, useRef, useState } from "react";
import { ArrowUpRight, List, PushPin, X } from "@phosphor-icons/react";
import { api } from "@/lib/api";
import { NAV, ROUTE_COUNT, routeFor } from "@/lib/routes";
import { cn } from "@/lib/utils";
import { useResource } from "@/lib/use-resource";
import { AppLock } from "./app-lock";
import { UpdateBadge } from "./update-badge";
import { ThemeToggle } from "./theme-toggle";
import { InstallPrompt } from "./install-prompt";
import { PageHelpButton } from "./page-help-button";
import { NotepadPanel } from "@/components/notepad/notepad-panel";
import { FirstRunTour } from "./first-run-tour";
import { AutoPageAssistant } from "@/components/agent/auto-page-assistant";

const EASE = [0.16, 1, 0.3, 1] as const;

function StatusDot() {
  const health = useResource(() => api.health());
  const online = !health.loading && !health.error;
  const label = health.loading ? "checking" : online ? "online" : "offline";
  return (
    <div className="flex items-center gap-2">
      <span className="relative flex h-1.5 w-1.5">
        {online ? (
          <span className="absolute inline-flex h-full w-full animate-ping bg-accent opacity-40" />
        ) : null}
        <span
          className={cn(
            "relative inline-flex h-1.5 w-1.5",
            online ? "bg-accent" : "bg-ink-3",
          )}
        />
      </span>
      <span className="font-mono text-[10px] uppercase tracking-[0.16em] text-ink-3">
        api {label}
      </span>
    </div>
  );
}

function Brand() {
  return (
    <Link href="/" className="group flex items-baseline gap-2">
      <span className="text-[17px] font-semibold tracking-[-0.04em] text-ink">PLACE</span>
      <span className="font-mono text-[11px] tracking-[0.2em] text-ink-3 transition-colors group-hover:text-accent">
        ME
      </span>
    </Link>
  );
}

function NavList({ onNavigate }: { onNavigate?: () => void }) {
  const pathname = usePathname();
  return (
    <nav aria-label="Sections" className="flex flex-col gap-6">
      {NAV.map((group) => (
        <div key={group.title}>
          <p className="gutter mb-2 px-2">{group.title}</p>
          <ul className="flex flex-col">
            {group.items.map((item) => {
              const active = routeFor(pathname)?.href === item.href;
              const Icon = item.icon;
              return (
                <li key={item.href}>
                  <Link
                    href={item.href}
                    onClick={onNavigate}
                    aria-current={active ? "page" : undefined}
                    className={cn(
                      "relative flex items-center gap-2.5 px-2 py-2 text-[13px] transition-colors duration-200",
                      active ? "text-accent-ink" : "text-ink-2 hover:text-ink",
                    )}
                  >
                    {active ? <span className="absolute inset-0 bg-accent" aria-hidden /> : null}
                    <Icon
                      size={15}
                      weight={active ? "fill" : "regular"}
                      className="relative z-10 shrink-0"
                      aria-hidden
                    />
                    <span className="relative z-10 flex-1 truncate">{item.label}</span>
                  </Link>
                </li>
              );
            })}
          </ul>
        </div>
      ))}
    </nav>
  );
}

function SidebarFooter({
  pinned,
  onPin,
  pinnedLabel,
}: {
  pinned: boolean;
  onPin: () => void;
  pinnedLabel: boolean;
}) {
  return (
    <div className="mt-auto flex flex-col gap-3 border-t border-line px-2 pt-4">
      <UpdateBadge />
      <div className="flex items-center justify-between">
        <StatusDot />
        <div className="flex items-center gap-1.5">
          <button
            type="button"
            onClick={onPin}
            aria-pressed={pinned}
            aria-label={pinned ? "Unpin navigation" : "Pin navigation open"}
            title={pinned ? "Unpin navigation" : "Pin navigation open"}
            className={cn(
              "grid h-8 w-8 place-items-center border transition-colors",
              pinned
                ? "border-accent bg-accent text-accent-ink"
                : "border-line text-ink-3 hover:border-accent hover:text-ink",
            )}
          >
            <PushPin size={12} weight={pinned ? "fill" : "regular"} />
          </button>
          <ThemeToggle />
        </div>
      </div>
      <p className="font-mono text-[10px] leading-relaxed tracking-[0.08em] text-ink-3">
        {ROUTE_COUNT} surfaces · {pinnedLabel ? "pinned open" : "hover to reveal"}
      </p>
    </div>
  );
}

export function AppShell({ children }: { children: React.ReactNode }) {
  const pathname = usePathname();
  const current = routeFor(pathname);
  const [open, setOpen] = useState(false);
  const [desktopOpen, setDesktopOpen] = useState(false);
  const [pinned, setPinned] = useState(false);
  const lock = useResource(() => api.authStatus());
  const closeTimer = useRef<number | null>(null);
  const opener = useRef<HTMLButtonElement>(null);
  const closer = useRef<HTMLButtonElement>(null);
  const panel = useRef<HTMLDivElement>(null);

  function closeNav() {
    setOpen(false);
    window.setTimeout(() => opener.current?.focus(), 0);
  }

  function reveal() {
    if (closeTimer.current) window.clearTimeout(closeTimer.current);
    setDesktopOpen(true);
  }

  function scheduleClose() {
    if (pinned) return;
    if (closeTimer.current) window.clearTimeout(closeTimer.current);
    closeTimer.current = window.setTimeout(() => setDesktopOpen(false), 220);
  }

  useEffect(() => {
    try {
      if (localStorage.getItem("career-nav-pinned") === "1") {
        setPinned(true);
        setDesktopOpen(true);
      }
    } catch {
      /* local storage can be blocked; hover still works */
    }
  }, []);

  function togglePinned() {
    setPinned((value) => {
      const next = !value;
      if (next) setDesktopOpen(true);
      try {
        localStorage.setItem("career-nav-pinned", next ? "1" : "0");
      } catch {
        /* the session still keeps the pin state */
      }
      return next;
    });
  }

  useEffect(() => {
    setOpen(false);
    if (!pinned) setDesktopOpen(false);
  }, [pathname, pinned]);

  useEffect(() => {
    if (pinned) setDesktopOpen(true);
  }, [pinned]);

  useEffect(() => {
    const previous = document.body.style.overflow;
    if (!open) return;
    document.body.style.overflow = "hidden";
    const timer = window.setTimeout(() => closer.current?.focus(), 30);
    return () => {
      window.clearTimeout(timer);
      document.body.style.overflow = previous;
    };
  }, [open]);

  useEffect(() => {
    function onKey(event: KeyboardEvent) {
      if (event.key === "Escape") {
        closeNav();
        if (!pinned) setDesktopOpen(false);
        return;
      }
      if (event.key !== "Tab" || !open || !panel.current) return;
      const focusable = panel.current.querySelectorAll<HTMLElement>(
        'a[href], button:not([disabled]), input, textarea, select, [tabindex]:not([tabindex="-1"])',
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
    return () => window.removeEventListener("keydown", onKey);
  }, [open, pinned]);

  // The marketing site (/site) is a standalone full-bleed page: no app
  // sidebar, no app lock — it describes the product, it is not the product.
  if (pathname === "/site" || pathname.startsWith("/site/")) {
    return <>{children}</>;
  }

  if (lock.data?.enabled && !lock.data.authenticated) {
    return <AppLock onUnlocked={lock.reload} />;
  }

  return (
    <div className="min-h-[100dvh]">
      <a
        href="#content"
        className="sr-only focus:not-sr-only focus:fixed focus:left-4 focus:top-4 focus:z-[100] focus:border focus:border-accent focus:bg-accent focus:px-3 focus:py-2 focus:font-mono focus:text-[11px] focus:uppercase focus:tracking-[0.12em] focus:text-accent-ink"
      >
        Skip to content
      </a>

      <motion.aside
        aria-label="Primary navigation"
        onMouseEnter={reveal}
        onMouseLeave={scheduleClose}
        onFocusCapture={reveal}
        initial={false}
        animate={{ x: desktopOpen ? 0 : -234 }}
        transition={{ duration: 0.34, ease: EASE }}
        className="fixed left-0 top-0 z-40 hidden h-[100dvh] w-[248px] flex-col border-r border-line bg-canvas px-3 py-5 shadow-[18px_0_40px_rgba(0,0,0,0.18)] lg:flex print:hidden"
      >
        <button
          type="button"
          onClick={reveal}
          aria-label="Reveal navigation"
          className="absolute -right-px top-0 flex h-full w-[14px] flex-col items-center justify-between border-l border-line bg-surface/80 py-4 transition-colors hover:bg-raise"
        >
          <span className="h-1.5 w-1.5 bg-accent" aria-hidden />
          <span className="font-mono text-[8px] uppercase tracking-[0.3em] text-ink-3 [writing-mode:vertical-rl]">
            Place Me
          </span>
          <span className="h-1.5 w-1.5 border border-ink-3" aria-hidden />
        </button>

        <div inert={!desktopOpen} className="flex min-h-0 flex-1 flex-col">
          <div className="px-2">
            <Brand />
          </div>
          <div className="mt-8 flex-1 overflow-y-auto pr-1">
            <NavList onNavigate={() => { if (!pinned) setDesktopOpen(false); }} />
          </div>
          <SidebarFooter pinned={pinned} onPin={togglePinned} pinnedLabel={pinned} />
        </div>
      </motion.aside>

      <div className="flex min-h-[100dvh] min-w-0 flex-col">
        <header className="safe-header sticky top-0 z-30 flex min-h-14 items-center gap-3 border-b border-line bg-canvas px-4 sm:px-6 lg:pl-5 print:hidden">
          <button
            ref={opener}
            type="button"
            onClick={() => setOpen(true)}
            aria-label="Open navigation"
            aria-expanded={open}
            aria-controls="mobile-nav"
            className="grid h-11 w-11 shrink-0 place-items-center border border-line text-ink-2 transition-colors hover:border-accent hover:text-ink lg:hidden"
          >
            <List size={16} weight="bold" />
          </button>
          <div className="lg:hidden">
            <Brand />
          </div>

          <div className="hidden min-w-0 items-baseline gap-3 lg:flex">
            <span className="font-mono text-[10px] uppercase tracking-[0.18em] text-ink-3">
              {current ? "Section" : "Not found"}
            </span>
            <span className="h-3 w-px bg-line-strong" aria-hidden />
            <span className="truncate text-[13px] text-ink">{current?.label ?? "Unknown"}</span>
            {current ? (
              <span className="truncate text-[12px] text-ink-3">— {current.hint}</span>
            ) : null}
          </div>

          <div className="ml-auto flex items-center gap-4">
            <a
              href="https://github.com/Santhosh595/place-me"
              target="_blank"
              rel="noreferrer"
              className="hidden items-center gap-1 font-mono text-[10px] uppercase tracking-[0.14em] text-ink-3 transition-colors hover:text-ink sm:flex"
            >
              Source
              <ArrowUpRight size={11} weight="bold" aria-hidden />
            </a>
            <span className="hidden h-3 w-px bg-line sm:block" aria-hidden />
            <div className="flex items-center gap-1.5">
              <span className="h-1.5 w-1.5 bg-accent" aria-hidden />
              <span className="font-mono text-[10px] uppercase tracking-[0.16em] text-ink-3">
                local
              </span>
            </div>
          </div>
        </header>

        <main id="content" tabIndex={-1} className="min-w-0 flex-1 scroll-mt-14 focus:outline-none print:p-0">
          <motion.div
            key={pathname}
            initial={{ opacity: 0, y: 4 }}
            animate={{ opacity: 1, y: 0 }}
            transition={{ duration: 0.16, ease: EASE }}
            className="mx-auto w-full max-w-[1680px] px-5 py-8 sm:px-8 lg:px-10 lg:py-10 print:max-w-none print:p-0"
          >
            {children}
          </motion.div>
        </main>
        <AutoPageAssistant />
      </div>

      <AnimatePresence>
        {open ? (
          <motion.div
            id="mobile-nav"
            role="dialog"
            aria-modal="true"
            aria-label="Navigation"
            className="fixed inset-0 z-50 lg:hidden print:hidden"
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            transition={{ duration: 0.18 }}
          >
            <button
              type="button"
              aria-label="Close navigation"
              onClick={closeNav}
              className="absolute inset-0 bg-canvas/80 backdrop-blur-sm"
            />
            <motion.aside
              ref={panel}
              initial={{ x: "-100%" }}
              animate={{ x: 0 }}
              exit={{ x: "-100%" }}
              transition={{ duration: 0.32, ease: EASE }}
              className="safe-drawer relative flex h-full w-[280px] flex-col border-r border-line bg-canvas px-3 py-5"
            >
              <div className="flex items-center justify-between px-2">
                <Brand />
                <button
                  ref={closer}
                  type="button"
                  onClick={closeNav}
                  aria-label="Close navigation"
                  className="grid h-11 w-11 shrink-0 place-items-center border border-line text-ink-2"
                >
                  <X size={16} weight="bold" />
                </button>
              </div>
              <div className="mt-8 flex-1 overflow-y-auto">
                <NavList onNavigate={() => setOpen(false)} />
              </div>
              <SidebarFooter pinned={pinned} onPin={togglePinned} pinnedLabel={false} />
            </motion.aside>
          </motion.div>
        ) : null}
      </AnimatePresence>

      <InstallPrompt />
      <FirstRunTour />
      <NotepadPanel />
      <PageHelpButton />
    </div>
  );
}
