"use client";

import { useState } from "react";
import { LockKey } from "@phosphor-icons/react";
import { api, describeError } from "@/lib/api";
import { Button } from "@/components/ui/kit";
import { Input } from "@/components/ui/form";

/**
 * The whole-app password gate.
 *
 * It is only shown when the backend reports a lock file and no live session.
 * The password never leaves this request; the server sets an HttpOnly cookie.
 */
export function AppLock({ onUnlocked }: { onUnlocked: () => void }) {
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function submit(event: React.FormEvent) {
    event.preventDefault();
    if (!password || busy) return;
    setBusy(true);
    setError(null);
    try {
      await api.login(password);
      setPassword("");
      onUnlocked();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusy(false);
    }
  }

  return (
    <main className="grid min-h-[100dvh] place-items-center bg-canvas px-4">
      <form
        onSubmit={submit}
        className="w-full max-w-sm border border-line bg-canvas-2 p-6 shadow-[0_24px_80px_rgba(0,0,0,0.28)]"
      >
        <div className="flex items-center gap-3">
          <span className="grid h-10 w-10 place-items-center border border-line text-accent">
            <LockKey size={18} weight="bold" aria-hidden />
          </span>
          <div>
            <p className="gutter">Career OS</p>
            <h1 className="text-[17px] tracking-[-0.02em] text-ink">This app is locked</h1>
          </div>
        </div>
        <p className="mt-4 text-[12px] leading-relaxed text-ink-2">
          Enter the password set for this install. It stays on your machine and is
          checked by the local server, not by a third party.
        </p>
        <label className="mt-5 flex flex-col gap-1.5">
          <span className="gutter">Password</span>
          <Input
            type="password"
            value={password}
            onChange={(event) => setPassword(event.target.value)}
            autoFocus
            autoComplete="current-password"
            aria-invalid={error ? true : undefined}
            disabled={busy}
          />
        </label>
        {error ? (
          <p role="alert" className="mt-2 text-[11px] text-ink-2">
            {error}
          </p>
        ) : null}
        <Button type="submit" variant="primary" disabled={busy || !password} className="mt-4 w-full">
          {busy ? "Unlocking…" : "Unlock"}
        </Button>
      </form>
    </main>
  );
}
