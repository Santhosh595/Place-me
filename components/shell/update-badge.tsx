"use client";

import { useEffect, useState } from "react";
import Link from "next/link";
import { ArrowUpRight } from "@phosphor-icons/react";
import { api, type UpdateStatus } from "@/lib/api";
import { cn } from "@/lib/utils";

const LOCAL_REFRESH_MS = 60_000;
const UPSTREAM_CHECK_MS = 5 * 60_000;

/**
 * Shows how many commits the running checkout is behind its upstream.
 *
 * The local count is cheap and refreshes every minute. Seeing new commits
 * requires a fetch, so that runs every five minutes and on first mount. Nothing
 * is applied here: the badge links to the manual update page.
 */
export function UpdateBadge() {
  const [status, setStatus] = useState<UpdateStatus | null>(null);

  useEffect(() => {
    let alive = true;

    async function readLocal() {
      try {
        const next = await api.updateStatus();
        if (alive) setStatus(next);
      } catch {
        /* offline or not a git checkout; the page still works */
      }
    }

    async function fetchUpstream() {
      try {
        const next = await api.checkUpdates();
        if (alive) setStatus(next);
      } catch {
        /* no network, dirty tree or no upstream: keep the last count */
      }
    }

    void readLocal();
    void fetchUpstream();
    const local = window.setInterval(readLocal, LOCAL_REFRESH_MS);
    const upstream = window.setInterval(fetchUpstream, UPSTREAM_CHECK_MS);
    return () => {
      alive = false;
      window.clearInterval(local);
      window.clearInterval(upstream);
    };
  }, []);

  if (!status) return null;
  const behind = status.behind;
  return (
    <Link
      href="/updates"
      title={
        behind > 0
          ? `${behind} commit${behind === 1 ? "" : "s"} behind ${status.upstream ?? "upstream"}`
          : "This checkout is up to date with its upstream"
      }
      className={cn(
        "flex items-center justify-between border px-2 py-1.5 font-mono text-[9.5px] uppercase tracking-[0.12em] transition-colors",
        behind > 0
          ? "border-accent/40 bg-accent/5 text-accent-ink hover:border-accent"
          : "border-line text-ink-3 hover:border-line-strong",
      )}
    >
      <span>
        {behind > 0 ? `${behind} update${behind === 1 ? "" : "s"} behind` : "up to date"}
      </span>
      <ArrowUpRight size={11} weight="bold" aria-hidden />
    </Link>
  );
}
