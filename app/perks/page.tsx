"use client";

import { useMemo, useState } from "react";
import { ArrowUpRight, GraduationCap, MagnifyingGlass, X } from "@phosphor-icons/react";
import { api, describeError } from "@/lib/api";
import { useResource } from "@/lib/use-resource";
import { PageHeader } from "@/components/page-header";
import { Stagger, StaggerItem } from "@/components/motion/primitives";
import {
  Badge,
  Button,
  EmptyState,
  ErrorNote,
  Gutter,
  Panel,
  Skeleton,
} from "@/components/ui/kit";
import { cn, titleCase } from "@/lib/utils";

export default function PerksPage() {
  const perks = useResource(() => api.perks());
  const [query, setQuery] = useState("");
  const [studentOnly, setStudentOnly] = useState(false);

  const items = useMemo(
    () => [...(perks.data ?? [])].sort((a, b) => (a.postedAt < b.postedAt ? 1 : -1)),
    [perks.data],
  );
  const student = items.filter((item) => item.isStudent).length;
  const filtered = useMemo(() => {
    const term = query.trim().toLowerCase();
    return items.filter((item) => {
      if (studentOnly && !item.isStudent) return false;
      if (!term) return true;
      return [item.title, item.description, item.category, item.sourceUrl]
        .join(" ")
        .toLowerCase()
        .includes(term);
    });
  }, [items, query, studentOnly]);

  const narrowed = query.trim().length > 0 || studentOnly;

  return (
    <div className="flex flex-col gap-8">
      <PageHeader
        eyebrow="Make · perks"
        title={
          <>
            Things you
            <br />
            can actually use.
          </>
        }
        lede="Student offers collected from the sources you connected, with the original link kept intact. Nothing is affiliate-tagged or rewritten."
        aside={
          <div className="flex items-end gap-8 border-l border-line pl-6">
            <div>
              <div className="mono-num text-[44px] leading-none tracking-[-0.04em] text-ink">
                {perks.loading ? "—" : items.length}
              </div>
              <p className="mt-2 font-mono text-[10px] uppercase tracking-[0.16em] text-ink-3">
                offers
              </p>
            </div>
            <div className="hidden sm:block">
              <div className="mono-num text-[44px] leading-none tracking-[-0.04em] text-ink">
                {perks.loading ? "—" : student}
              </div>
              <p className="mt-2 font-mono text-[10px] uppercase tracking-[0.16em] text-ink-3">
                student-only
              </p>
            </div>
          </div>
        }
      />

      {perks.error ? (
        <Panel>
          <ErrorNote
            title="Perks did not load"
            detail={describeError(perks.error)}
            action={<Button onClick={perks.reload}>Try again</Button>}
          />
        </Panel>
      ) : perks.loading ? (
        <div className="grid gap-4 md:grid-cols-2">
          {[0, 1, 2, 3].map((index) => (
            <Skeleton key={index} className="h-52" />
          ))}
        </div>
      ) : items.length === 0 ? (
        <Panel>
          <EmptyState
            title="No offers yet."
            body="The perks source has not reported anything. Once it syncs, offers appear here with their category, eligibility and original link."
            action={<Badge>waiting for first sync</Badge>}
          />
        </Panel>
      ) : (
        <div className="flex flex-col gap-4">
          <div className="flex flex-col gap-3 border border-line bg-surface/70 p-3 sm:flex-row sm:items-center">
            <label className="relative flex min-w-0 flex-1 items-center">
              <MagnifyingGlass size={15} className="absolute left-3 text-ink-3" aria-hidden />
              <span className="sr-only">Search perks</span>
              <input
                value={query}
                onChange={(event) => setQuery(event.target.value)}
                placeholder="Search offer, brand, category…"
                className="h-10 w-full border border-line bg-canvas pl-9 pr-9 text-[13px] text-ink placeholder:text-ink-3 focus:border-accent focus:outline-none"
              />
              {query ? (
                <button
                  type="button"
                  onClick={() => setQuery("")}
                  aria-label="Clear search"
                  className="absolute right-2 grid h-6 w-6 place-items-center text-ink-3 hover:text-ink"
                >
                  <X size={13} weight="bold" />
                </button>
              ) : null}
            </label>

            <button
              type="button"
              onClick={() => setStudentOnly((value) => !value)}
              aria-pressed={studentOnly}
              className={cn(
                "inline-flex h-10 items-center justify-center gap-2 border px-3 font-mono text-[10px] uppercase tracking-[0.12em] transition-colors",
                studentOnly
                  ? "border-accent bg-accent text-accent-ink"
                  : "border-line text-ink-2 hover:border-line-strong hover:text-ink",
              )}
            >
              <GraduationCap size={13} weight="bold" aria-hidden />
              Student only
            </button>

            <span
              role="status"
              aria-live="polite"
              className="mono-num shrink-0 self-end px-2 text-[11px] text-ink-3 sm:self-auto"
            >
              {narrowed ? `${filtered.length} of ${items.length} shown` : ""}
            </span>
          </div>

          {filtered.length === 0 ? (
            <Panel>
              <EmptyState
                title="No offer matches."
                body={
                  studentOnly && student === 0
                    ? "No offer in this feed is tagged student-only. The tag comes from the publisher; turning the filter off shows everything again."
                    : "The search is narrower than the catalogue. Clear it to see every collected offer."
                }
                action={
                  <Button
                    onClick={() => {
                      setQuery("");
                      setStudentOnly(false);
                    }}
                  >
                    Clear filters
                  </Button>
                }
              />
            </Panel>
          ) : (
            <Stagger
              key={`${query}:${studentOnly}`}
              className="grid gap-px bg-line md:grid-cols-2"
              step={0.04}
            >
              {filtered.length % 2 === 1 ? (
                <StaggerItem key="filler" className="hidden min-w-0 bg-surface md:block">
                  {null}
                </StaggerItem>
              ) : null}
              {filtered.map((item, index) => (
                <StaggerItem key={item.id} className="min-w-0">
                  <article className="group flex h-full flex-col gap-4 bg-surface p-5 transition-colors hover:bg-raise/70">
                    <div className="flex items-start justify-between gap-4">
                      <div className="flex flex-wrap items-center gap-2">
                        <Badge tone="quiet">{titleCase(item.category)}</Badge>
                        {item.isStudent ? (
                          <Badge>
                            <GraduationCap size={11} weight="bold" aria-hidden />
                            student
                          </Badge>
                        ) : null}
                      </div>
                      <span className="mono-num shrink-0 text-[10px] text-ink-3">
                        {String(index + 1).padStart(2, "0")}
                      </span>
                    </div>

                    <div className="flex-1">
                      <h2 className="text-[16px] font-medium leading-snug tracking-[-0.02em] text-ink">
                        {item.title}
                      </h2>
                      <p className="mt-2 line-clamp-4 text-[12.5px] leading-relaxed text-ink-2">
                        {item.description}
                      </p>
                    </div>

                    <div className="flex items-center justify-between gap-4 border-t border-line pt-3">
                      <span className="font-mono text-[9.5px] uppercase tracking-[0.12em] text-ink-3">
                        posted {item.postedAt}
                      </span>
                      <a
                        href={item.offerUrl}
                        target="_blank"
                        rel="noreferrer"
                        className="inline-flex items-center gap-1.5 font-mono text-[10px] uppercase tracking-[0.14em] text-ink transition-colors group-hover:text-accent"
                      >
                        Claim
                        <ArrowUpRight size={11} weight="bold" aria-hidden />
                      </a>
                    </div>
                  </article>
                </StaggerItem>
              ))}
            </Stagger>
          )}
        </div>
      )}

      <Gutter>
        Eligibility wording comes from the source. A missing “student” tag does not mean
        the offer is open to everyone.
      </Gutter>
    </div>
  );
}
