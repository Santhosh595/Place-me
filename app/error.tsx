"use client";

import { useEffect } from "react";
import Link from "next/link";
import { ArrowClockwise, ArrowLeft } from "@phosphor-icons/react";

export default function ErrorBoundary({
  error,
  reset,
}: {
  error: Error & { digest?: string };
  reset: () => void;
}) {
  useEffect(() => {
    console.error(error);
  }, [error]);

  return (
    <div className="flex min-h-[60dvh] flex-col justify-center">
      <p className="gutter">Error · render failed</p>
      <h1 className="mt-4 max-w-[18ch] text-[clamp(2.2rem,6vw,4.6rem)] font-semibold leading-[0.96] tracking-[-0.05em] text-ink">
        This surface
        <br />
        stopped.
      </h1>
      <p className="mt-6 max-w-[52ch] text-[14px] leading-relaxed text-ink-2">
        The page threw while rendering. The data is still on the server; retrying
        re-runs this route rather than pretending the screen loaded.
      </p>
      {error.message ? (
        <p className="mt-4 max-w-[70ch] border border-line px-3 py-2 font-mono text-[10.5px] leading-relaxed text-ink-3">
          {error.message}
          {error.digest ? ` · ${error.digest}` : ""}
        </p>
      ) : null}
      <div className="mt-8 flex flex-wrap items-center gap-2">
        <button
          type="button"
          onClick={reset}
          className="inline-flex h-9 items-center gap-2 border border-accent bg-accent px-3.5 font-mono text-[10px] uppercase tracking-[0.14em] text-accent-ink"
        >
          <ArrowClockwise size={12} weight="bold" aria-hidden />
          Try again
        </button>
        <Link
          href="/"
          className="inline-flex h-9 items-center gap-2 border border-line-strong px-3.5 font-mono text-[10px] uppercase tracking-[0.14em] text-ink transition-colors hover:border-accent"
        >
          <ArrowLeft size={12} weight="bold" aria-hidden />
          Overview
        </Link>
      </div>
    </div>
  );
}
