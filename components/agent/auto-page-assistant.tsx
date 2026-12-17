"use client";

import { useCallback } from "react";
import { usePathname } from "next/navigation";
import { PageAssistant } from "@/components/agent/page-assistant";

const MAX_CONTEXT = 12_000;

type PageInfo = { page: string; label: string; focus: string };

// Mirrors the static PAGES list in crates/api/src/routes_copilot.rs. Routes
// already carrying their own assistant (applications, opportunities) and
// routes without a backend page key are intentionally absent.
const PAGES: Record<string, PageInfo> = {
  "/": { page: "dashboard", label: "Dashboard", focus: "activity, deadlines and next actions" },
  "/trust": { page: "trust", label: "Trust check", focus: "a posting you are checking" },
  "/resume": { page: "resume", label: "Resume", focus: "the canonical resume" },
  "/resume/edit": { page: "resume", label: "Resume editor", focus: "resume entries and exports" },
  "/gap": { page: "gap", label: "Skill gap", focus: "evidence against a posting" },
  "/growth": { page: "growth", label: "Growth", focus: "proof, practice and offers" },
  "/college": { page: "college", label: "College", focus: "transcript records" },
  "/profile/education": { page: "college", label: "College record", focus: "transcript records" },
  "/hackathons": { page: "hackathons", label: "Hackathons", focus: "entries and project links" },
  "/learning": { page: "learning", label: "Learning", focus: "courses and study tasks" },
  "/roadmap": { page: "roadmap", label: "Roadmap", focus: "goals and milestones" },
  "/targets": { page: "targets", label: "Targets", focus: "target companies and roles" },
  "/sources": { page: "sources", label: "Sources", focus: "enabled job feeds" },
  "/calendar": { page: "calendar", label: "Calendar", focus: "deadlines and scheduled work" },
  "/insights": { page: "insights", label: "Insights", focus: "trends from your records" },
  "/review": { page: "review", label: "Review", focus: "the spaced review queue" },
  "/offer": { page: "offer", label: "Offer", focus: "offer comparison and negotiation" },
  "/workspace": { page: "workspace", label: "Workspace", focus: "private files and folders" },
  "/perks": { page: "perks", label: "Perks", focus: "student discounts" },
  "/apps": { page: "apps", label: "Apps", focus: "saved tools" },
  "/copilot": { page: "copilot", label: "Copilot", focus: "the task workspace" },
  "/settings": { page: "settings", label: "Settings", focus: "providers and appearance" },
  "/diagnostics": { page: "diagnostics", label: "Diagnostics", focus: "local health checks" },
};

export function AutoPageAssistant() {
  const pathname = usePathname();
  const info = PAGES[pathname];
  const getContext = useCallback(() => {
    const main = document.getElementById("content");
    const visible = main?.innerText ?? main?.textContent ?? "";
    return visible.slice(0, MAX_CONTEXT);
  }, []);

  if (!info) return null;
  return (
    <PageAssistant
      page={info.page}
      label={info.label}
      context=""
      getContext={getContext}
      suggestions={[
        "What needs attention first?",
        `What is missing about ${info.focus}?`,
        "Which facts here are uncertain?",
      ]}
    />
  );
}
