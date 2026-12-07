"use client";

import Link from "next/link";
import { usePathname } from "next/navigation";
import { useResource } from "@/lib/use-resource";
import { api } from "@/lib/api";
import { cn } from "@/lib/utils";
import { Badge } from "@/components/ui/kit";

/**
 * Profile sub-navigation + completion checklist.
 *
 * Completion is computed from real stored data (profile row, resume doc,
 * hackathons, skills) — never from localStorage guesses — so the checklist
 * is honest on any device. Each step links straight to the sub-page that
 * fills it.
 */

export const PROFILE_SECTIONS = [
  { href: "/profile", label: "Basics", match: (p: string) => p === "/profile" },
  { href: "/profile/contact", label: "Contact & links", match: (p: string) => p.startsWith("/profile/contact") },
  { href: "/profile/education", label: "Education", match: (p: string) => p.startsWith("/profile/education") },
  { href: "/profile/achievements", label: "Achievements", match: (p: string) => p.startsWith("/profile/achievements") },
  { href: "/profile/skills", label: "Skills", match: (p: string) => p.startsWith("/profile/skills") },
  { href: "/profile/experience", label: "Experience", match: (p: string) => p.startsWith("/profile/experience") },
  { href: "/profile/goals", label: "Goals", match: (p: string) => p.startsWith("/profile/goals") },
] as const;

export function useProfileCompletion() {
  const profile = useResource(() => api.profile());
  const resume = useResource(() => api.resumeProfile());
  const hackathons = useResource(() => api.hackathons());
  const skills = useResource(() => api.skills());
  const college = useResource(() => api.collegeRecords());

  const doc = resume.data;
  const contact = doc?.contact;
  const sections = doc?.sections ?? {};
  const sectionCount = (key: string) => (sections[key] ?? []).length;

  const steps = [
    {
      label: "Basics — name, college, targets",
      done: Boolean(profile.data?.name?.trim() && profile.data?.college?.trim()),
      href: "/profile",
    },
    {
      label: "Contact — email and links",
      done: Boolean(contact?.email?.trim() || (contact?.links?.length ?? 0) > 0),
      href: "/profile/contact",
    },
    {
      label: "Education — transcript or entry",
      done: (college.data?.length ?? 0) > 0 || sectionCount("education") > 0,
      href: "/profile/education",
    },
    {
      label: "One achievement — hackathon, certificate, or win",
      done:
        (hackathons.data?.items?.length ?? 0) > 0 ||
        sectionCount("achievements") > 0 ||
        sectionCount("certificates") > 0 ||
        sectionCount("badges") > 0,
      href: "/profile/achievements",
    },
    {
      label: "One skill with proof",
      done: (skills.data?.length ?? 0) > 0,
      href: "/profile/skills",
    },
  ];

  return {
    steps,
    doneCount: steps.filter((s) => s.done).length,
    loading: profile.loading || skills.loading,
  };
}

export function ProfileSubnav() {
  const pathname = usePathname();
  const { steps, doneCount, loading } = useProfileCompletion();

  return (
    <div className="flex flex-col gap-4">
      <nav aria-label="Profile sections" className="flex flex-wrap gap-2">
        {PROFILE_SECTIONS.map((section) => {
          const active = section.match(pathname);
          return (
            <Link
              key={section.href}
              href={section.href}
              aria-current={active ? "page" : undefined}
              className={cn(
                "inline-flex min-h-11 sm:min-h-0 items-center border px-3 py-1.5 font-mono text-[10px] uppercase tracking-[0.12em] transition-colors",
                active
                  ? "border-accent bg-accent text-accent-ink"
                  : "border-line text-ink-2 hover:border-line-strong hover:text-ink",
              )}
            >
              {section.label}
            </Link>
          );
        })}
      </nav>

      <div className="flex flex-wrap items-center gap-x-4 gap-y-2 border border-line bg-surface px-4 py-3">
        <span className="font-mono text-[10px] uppercase tracking-[0.14em] text-ink-3">
          Profile {loading ? "…" : `${doneCount}/${steps.length}`}
        </span>
        {steps.map((step) => (
          <Link
            key={step.href}
            href={step.href}
            className={cn(
              "flex items-center gap-1.5 text-[11.5px] transition-colors",
              step.done ? "text-ink-3" : "text-ink hover:text-accent",
            )}
          >
            <span
              aria-hidden
              className={cn(
                "grid h-4 w-4 shrink-0 place-items-center border font-mono text-[9px]",
                step.done ? "border-accent bg-accent text-accent-ink" : "border-line-strong text-ink-3",
              )}
            >
              {step.done ? "✓" : "·"}
            </span>
            {step.label}
          </Link>
        ))}
        <Badge tone="quiet" className="ml-auto hidden sm:inline-flex">
          one page · every section
        </Badge>
      </div>
    </div>
  );
}
