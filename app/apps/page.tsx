"use client";

import { useState } from "react";
import { ArrowSquareOut, Globe, Plus } from "@phosphor-icons/react";
import { api, describeError, type AppEntry } from "@/lib/api";
import { useResource } from "@/lib/use-resource";
import { PageHeader } from "@/components/page-header";
import { Reveal } from "@/components/motion/primitives";
import { Badge, Button, ErrorNote, Gutter, Panel, PanelHead, Skeleton, Stat } from "@/components/ui/kit";
import { Field, FormError, FormNotice, Input, Select } from "@/components/ui/form";
import { SocialLinks } from "@/components/apps/social-links";
import { DeleteButton } from "@/components/ui/delete-button";

const CATEGORIES = ["developer", "student", "employee"];

export default function AppsPage() {
  const apps = useResource(() => api.apps());
  const [name, setName] = useState("");
  const [category, setCategory] = useState("student");
  const [webUrl, setWebUrl] = useState("");
  const [appScheme, setAppScheme] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [opening, setOpening] = useState<string | null>(null);

  const all = [...(apps.data?.builtin ?? []), ...(apps.data?.custom ?? [])];

  function isSafeScheme(s: string): boolean {
    const t = s.trim();
    if (!t || t.length > 512) return false;
    if (/^(https?|javascript|data|file|blob|about|vbscript):/i.test(t)) return false;
    const colon = t.indexOf(":");
    if (colon <= 0) return false;
    const scheme = t.slice(0, colon);
    if (!/^[a-z0-9+\-.]+$/i.test(scheme)) return false;
    return true;
  }

  async function launch(app: AppEntry) {
    setOpening(app.id);
    setError(null);
    try {
      await api.openApp(app.id);
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    }
    const web = () => window.open(app.webUrl, "_blank", "noopener,noreferrer");
    if (app.appScheme && isSafeScheme(app.appScheme)) {
      const before = Date.now();
      window.location.href = app.appScheme.trim();
      window.setTimeout(() => {
        if (document.visibilityState === "visible" && Date.now() - before < (apps.data?.handoverGraceMs ?? 800)) {
          web();
        }
      }, apps.data?.handoverGraceMs ?? 800);
    } else {
      web();
    }
    window.setTimeout(() => {
      setOpening(null);
      apps.reload();
    }, 500);
  }

  async function add(event: React.FormEvent) {
    event.preventDefault();
    if (!name.trim()) {
      setError("An app needs a name.");
      return;
    }
    if (!/^https?:\/\//i.test(webUrl.trim())) {
      setError("The web link must start with http:// or https://.");
      return;
    }
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      await api.addApp({
        name: name.trim(),
        category,
        webUrl: webUrl.trim(),
        appScheme: appScheme.trim() || undefined,
        icon: "globe",
      });
      setNotice("App added. Opening it records the first use.");
      setName("");
      setWebUrl("");
      setAppScheme("");
      apps.reload();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    } finally {
      setBusy(false);
    }
  }

  async function remove(app: AppEntry) {
    if (!window.confirm(`Remove “${app.name}” from your launcher?`)) return;
    setError(null);
    try {
      await api.deleteApp(app.id);
      apps.reload();
    } catch (cause) {
      setError(describeError(cause instanceof Error ? cause : new Error(String(cause))));
    }
  }

  return (
    <div className="flex flex-col gap-8">
      <PageHeader
        eyebrow="Today · launcher"
        title={
          <>
            The tools,
            <br />
            one click away.
          </>
        }
        lede="A catalogue plus the apps you add yourself. The native scheme is tried first and the web link is the fallback; opening an app is recorded, never guessed."
        aside={
          <div className="flex items-end gap-8 border-l border-line pl-6">
            <Stat value={apps.loading ? "—" : all.length} label="apps" />
            <Stat value={apps.loading ? "—" : apps.data?.totalOpens ?? 0} label="opens" />
          </div>
        }
      />

      <div className="grid gap-4 lg:grid-cols-12">
        <div className="flex min-w-0 flex-col gap-4 lg:col-span-8">
          <Reveal>
            <Panel>
              <PanelHead
                label="Frequently used"
                action={<Badge tone="quiet">{apps.data?.frequent.length ?? 0} ranked</Badge>}
              />
              {apps.error ? (
                <ErrorNote title="The launcher did not load" detail={describeError(apps.error)} action={<Button onClick={apps.reload}>Try again</Button>} />
              ) : apps.loading ? (
                <div className="p-4"><Skeleton className="h-16 w-full" /></div>
              ) : (apps.data?.frequent ?? []).length === 0 ? (
                <p className="px-4 py-4 text-[12px] leading-relaxed text-ink-2">
                  Nothing opened yet. The ranking starts after the first recorded open; there is no synthetic “popular” order.
                </p>
              ) : (
                <ul className="divide-y divide-line">
                  {(apps.data?.frequent ?? []).map((frequent) => {
                    const app = all.find((item) => item.id === frequent.appId);
                    return (
                      <li key={frequent.appId} className="flex items-center gap-3 px-4 py-2.5">
                        <span className="min-w-0 flex-1 truncate text-[12.5px] text-ink">{frequent.name}</span>
                        <span className="font-mono text-[9.5px] uppercase tracking-[0.1em] text-ink-3">{frequent.opens} opens</span>
                        {app ? <Button variant="quiet" onClick={() => void launch(app)}>Open</Button> : null}
                      </li>
                    );
                  })}
                </ul>
              )}
            </Panel>
          </Reveal>

          {CATEGORIES.map((group) => {
            const items = all.filter((app) => app.category === group);
            if (items.length === 0) return null;
            return (
              <Panel key={group}>
                <PanelHead label={group} action={<span className="mono-num text-[10px] text-ink-3">{items.length}</span>} />
                <ul className="grid gap-px bg-line sm:grid-cols-2">
                  {items.map((app) => (
                    <li key={app.id} className="flex items-start gap-3 bg-surface px-4 py-3">
                      <Globe size={15} className="mt-0.5 shrink-0 text-ink-3" aria-hidden />
                      <div className="min-w-0 flex-1">
                        <p className="truncate text-[12.5px] text-ink">{app.name}</p>
                        <p className="mt-0.5 truncate font-mono text-[9px] uppercase tracking-[0.08em] text-ink-3">
                          {app.builtin ? "built in" : "yours"}{app.appScheme ? " · native scheme" : " · web only"}
                        </p>
                      </div>
                      <div className="flex shrink-0 items-center gap-1">
                        <Button variant="quiet" onClick={() => void launch(app)} disabled={opening === app.id} aria-label={`Open ${app.name}`}>
                          <ArrowSquareOut size={11} weight="bold" />
                        </Button>
                        {!app.builtin ? (
                          <DeleteButton label={`Remove ${app.name}`} onClick={() => void remove(app)} />
                        ) : null}
                      </div>
                    </li>
                  ))}
                </ul>
              </Panel>
            );
          })}
        </div>

        <div className="flex min-w-0 flex-col gap-4 lg:col-span-4">
          <Panel>
            <PanelHead label="Quick links" action={<Badge tone="quiet">external</Badge>} />
            <div className="p-4">
              <SocialLinks />
              <p className="mt-3 text-[10.5px] leading-relaxed text-ink-3">
                Each tile opens its platform directly in a new tab. These are shortcuts, not imported profiles.
              </p>
            </div>
          </Panel>

          <Panel>
            <PanelHead label="Add your own" />
            <form onSubmit={add} className="flex flex-col gap-3 p-4">
              <Field label="Name">
                <Input value={name} onChange={(event) => setName(event.target.value)} placeholder="Campus portal" />
              </Field>
              <Field label="Web link">
                <Input value={webUrl} onChange={(event) => setWebUrl(event.target.value)} placeholder="https://…" />
              </Field>
              <Field label="Category">
                <Select value={category} onChange={(event) => setCategory(event.target.value)}>
                  {CATEGORIES.map((item) => <option key={item} value={item}>{item}</option>)}
                </Select>
              </Field>
              <Field label="Native scheme" hint="Optional. Something like myapp:// — not an http URL.">
                <Input value={appScheme} onChange={(event) => setAppScheme(event.target.value)} placeholder="myapp://" />
              </Field>
              {notice ? <FormNotice>{notice}</FormNotice> : null}
              {error ? <FormError>{error}</FormError> : null}
              <Button type="submit" variant="primary" disabled={busy}>
                <Plus size={11} weight="bold" aria-hidden />
                {busy ? "Adding…" : "Add app"}
              </Button>
            </form>
          </Panel>

          <div className="flex flex-col items-start gap-2">
            <Badge tone="quiet">no tracking beyond opens</Badge>
            <Gutter>
              The launcher records an open so “frequently used” is real. It does not inspect what you do inside the app.
            </Gutter>
          </div>
        </div>
      </div>
    </div>
  );
}
