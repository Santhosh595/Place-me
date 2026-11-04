import type { Icon } from "@phosphor-icons/react";
import {
  Compass,
  CalendarBlank,
  ChartLineUp,
  FileText,
  Gear,
  GraduationCap,
  Gauge,
  MapTrifold,
  Robot,
  ShieldCheck,
  SquaresFour,
  Stack,
  Target,
  Sparkle,
  Database,
  Wrench,
  AppWindow,
  ShieldWarning,
  ListChecks,
  BookOpen,
  FolderOpen,
  Trophy,
  Globe,
  Clock,
  EnvelopeSimple,
  Megaphone,
  ArrowClockwise,
  Browser,
} from "@phosphor-icons/react/dist/ssr";

export type NavItem = {
  href: string;
  label: string;
  icon: Icon;
  hint: string;
};

export type NavGroup = {
  title: string;
  items: NavItem[];
};

/** The whole surface. Every route below has a real page behind it. */
export const NAV: NavGroup[] = [
  {
    title: "Today",
    items: [
      { href: "/", label: "Overview", icon: Gauge, hint: "What needs attention" },
      { href: "/copilot", label: "Copilot", icon: Robot, hint: "Reads first, writes on approval" },
      { href: "/schedules", label: "Schedules", icon: Clock, hint: "Background runs that ask before writing" },
      { href: "/apps", label: "Launcher", icon: AppWindow, hint: "Tools you actually open" },
    ],
  },
  {
    title: "Find",
    items: [
      { href: "/opportunities", label: "Opportunities", icon: Compass, hint: "Internships, roles, hackathons" },
      { href: "/offer", label: "Offer check", icon: ShieldWarning, hint: "Read an offer before signing" },
      { href: "/applications", label: "Applications", icon: Stack, hint: "Pipeline and follow-ups" },
      { href: "/browser", label: "Browser apply", icon: Globe, hint: "Prepare, review, then submit" },
      { href: "/private-browser", label: "Private browser", icon: Browser, hint: "Signed-in sessions, approved actions" },
      { href: "/calendar", label: "Calendar", icon: CalendarBlank, hint: "Deadlines, one list" },
    ],
  },
  {
    title: "Grow",
    items: [
      { href: "/growth", label: "Growth", icon: Sparkle, hint: "Proof, drills, contacts, offers" },
      { href: "/roadmap", label: "Roadmap", icon: MapTrifold, hint: "Milestones in order" },
      { href: "/learning", label: "Learning", icon: GraduationCap, hint: "Skills and courses" },
      { href: "/gap", label: "Gap map", icon: ListChecks, hint: "What a job asks that you cannot show" },
      { href: "/resources", label: "Resources", icon: BookOpen, hint: "Courses, books, next action" },
      { href: "/review", label: "Review", icon: ListChecks, hint: "Rows missing a date" },
      { href: "/insights", label: "Insights", icon: ChartLineUp, hint: "Trends, not vanity" },
    ],
  },
  {
    title: "Academics",
    items: [
      { href: "/college", label: "College record", icon: GraduationCap, hint: "Transcripts, marks, attendance" },
    ],
  },
  {
    title: "Make",
    items: [
      { href: "/hackathons", label: "Hackathons", icon: Trophy, hint: "What you built, where it lives" },
      { href: "/content", label: "Content studio", icon: Megaphone, hint: "Weekly posts, approved once" },
      { href: "/resume", label: "Resume", icon: FileText, hint: "One document, many drafts" },
      { href: "/workspace", label: "Workspace", icon: FolderOpen, hint: "Files, evidence, JD match" },
      { href: "/perks", label: "Perks", icon: Sparkle, hint: "Student offers worth having" },
    ],
  },
  {
    title: "System",
    items: [
      { href: "/targets", label: "Targets", icon: Target, hint: "What you are aiming at" },
      { href: "/trust", label: "Scam Shield", icon: ShieldCheck, hint: "Trust rules and quarantine" },
      { href: "/sources", label: "Sources", icon: Database, hint: "Connectors, syncs, health" },
      { href: "/updates", label: "Updates", icon: ArrowClockwise, hint: "Check, back up, restart" },
      { href: "/diagnostics", label: "Diagnostics", icon: Wrench, hint: "Doctor, audit, search" },
      { href: "/settings", label: "Settings", icon: Gear, hint: "Providers, data, keys" },
      { href: "/integrations", label: "Integrations", icon: EnvelopeSimple, hint: "Gmail and external accounts" },
    ],
  },
];

export const ROUTE_COUNT = NAV.reduce((n, group) => n + group.items.length, 0);

/** Flat lookup for titles and placeholder copy. */
export const ROUTES: NavItem[] = NAV.flatMap((group) => group.items);

export function routeFor(pathname: string): NavItem | undefined {
  return ROUTES.find((item) => item.href === pathname);
}

export const GROUP_ICON = SquaresFour;
