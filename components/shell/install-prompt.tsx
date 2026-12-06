"use client";

import { useEffect, useState } from "react";
import { DeviceMobile, Share, X } from "@phosphor-icons/react";
import { Button } from "@/components/ui/kit";

/**
 * "Install Place Me on this phone" affordance.
 *
 * Android/Chrome fire `beforeinstallprompt`; iOS Safari never does, so there
 * the only path is Share → Add to Home Screen and the card must say so.
 * Renders nothing when already installed (standalone display mode), already
 * dismissed this browser, or not on a phone-sized viewport — a desktop
 * visitor gains nothing from an install banner for a phone window.
 */

type BeforeInstallPromptEvent = Event & {
  prompt: () => Promise<void>;
  userChoice: Promise<{ outcome: "accepted" | "dismissed" }>;
};

const DISMISS_KEY = "place-me-install-dismissed";

function isStandalone(): boolean {
  if (typeof window === "undefined") return false;
  const nav = window.navigator as Navigator & { standalone?: boolean };
  return (
    window.matchMedia("(display-mode: standalone)").matches ||
    nav.standalone === true
  );
}

export function InstallPrompt() {
  const [deferred, setDeferred] = useState<BeforeInstallPromptEvent | null>(null);
  const [showIosHint, setShowIosHint] = useState(false);
  const [dismissed, setDismissed] = useState(true);

  useEffect(() => {
    if (isStandalone()) return;
    try {
      if (localStorage.getItem(DISMISS_KEY) === "1") return;
    } catch {
      /* storage blocked: still show, dismissal just won't persist */
    }
    setDismissed(false);

    const onPrompt = (event: Event) => {
      event.preventDefault();
      setDeferred(event as BeforeInstallPromptEvent);
    };
    window.addEventListener("beforeinstallprompt", onPrompt);

    const ua = window.navigator.userAgent;
    const isIos = /iphone|ipad|ipod/i.test(ua);
    const isCoarse = window.matchMedia("(pointer: coarse)").matches;
    if (isIos && isCoarse) setShowIosHint(true);

    return () => window.removeEventListener("beforeinstallprompt", onPrompt);
  }, []);

  function dismiss() {
    setDismissed(true);
    try {
      localStorage.setItem(DISMISS_KEY, "1");
    } catch {
      /* see above */
    }
  }

  async function install() {
    if (!deferred) return;
    await deferred.prompt();
    const choice = await deferred.userChoice;
    setDeferred(null);
    if (choice.outcome === "accepted") dismiss();
  }

  if (dismissed || (!deferred && !showIosHint)) return null;

  return (
    <div
      role="status"
      className="safe-bottom fixed inset-x-3 bottom-3 z-40 flex items-start gap-3 border border-line-strong bg-surface p-4 shadow-[0_16px_40px_rgba(0,0,0,0.35)] sm:inset-x-auto sm:right-5 sm:max-w-sm"
    >
      <span className="mt-0.5 shrink-0 text-accent">
        <DeviceMobile size={18} weight="bold" aria-hidden />
      </span>
      <div className="min-w-0 flex-1">
        <p className="text-[13px] font-semibold text-ink">Install Place Me on this phone</p>
        {deferred ? (
          <>
            <p className="mt-1 text-[12px] leading-relaxed text-ink-2">
              One tap from your home screen, full-screen like an app. Your data
              still lives on your laptop.
            </p>
            <div className="mt-3 flex gap-2">
              <Button variant="primary" onClick={() => void install()}>
                Install
              </Button>
              <Button variant="quiet" onClick={dismiss}>
                Not now
              </Button>
            </div>
          </>
        ) : (
          <p className="mt-1 flex items-start gap-1.5 text-[12px] leading-relaxed text-ink-2">
            <Share size={14} className="mt-0.5 shrink-0" aria-hidden />
            <span>
              Tap Share, then <span className="text-ink">Add to Home Screen</span> —
              Place Me then launches full-screen like an app.
            </span>
          </p>
        )}
      </div>
      <button
        type="button"
        onClick={dismiss}
        aria-label="Dismiss install prompt"
        className="grid h-11 w-11 shrink-0 place-items-center text-ink-3 transition-colors hover:text-ink"
      >
        <X size={15} weight="bold" />
      </button>
    </div>
  );
}
