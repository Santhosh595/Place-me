/**
 * Per-page help content: why each page exists, what you can do there, and
 * the honest limits (what the page refuses to do). Rendered by the `( ? )`
 * button in the shell (`components/shell/page-help-button.tsx`), keyed by
 * pathname so every route — including ones without a PageHeader — explains
 * itself.
 *
 * Copy rules, matching the rest of the app: no invented capabilities, no
 * readiness scores, no fake data. If a page cannot do something, say so.
 */

export type PageHelp = {
  /** One line: why this page exists. */
  purpose: string;
  /** Concrete things the reader can do on this page. */
  actions: string[];
  /** Honest limits — what the page deliberately does not do. */
  limits?: string[];
};

export const PAGE_HELP: Record<string, PageHelp> = {
  "/profile": {
    purpose:
      "The one place to add everything about you: basics and targets first, then contact, education, achievements, skills, experience, and goals — each as its own sub-page, all writing the same rows the rest of the app reads.",
    actions: [
      "Fill Basics (name, college, graduation year, role/location targets), then work down the checklist at the top — it is computed from your real stored data.",
      "Use the sub-navigation to jump straight to Contact, Education, Achievements, Skills, Experience, or Goals.",
    ],
    limits: [
      "This hub reuses the existing pages' APIs and forms — there is no second copy of your profile anywhere. The original pages (Targets, College, Hackathons, Growth, Resume Edit) stay fully usable.",
      "Nothing here is seeded: an empty section says so instead of inventing a student.",
    ],
  },
  "/profile/contact": {
    purpose:
      "How people reach you: email, phone, and the links recruiters actually open (GitHub, LinkedIn, portfolio), plus your About paragraph — the contact block every resume export carries.",
    actions: [
      "Add email and links one per line; saved titles stay your words.",
      "Toggle phone inclusion explicitly — it is excluded from exports until you opt in.",
    ],
    limits: ["Writes the same resume document Resume → Edit edits; there is only one contact block."],
  },
  "/profile/education": {
    purpose:
      "Your degree from the source document: upload a marksheet/transcript and the server fills only the fields it actually states — or add the degree entry by hand in Resume → Edit.",
    actions: [
      "Upload a transcript PDF/image; the original lands in Workspace and parsed values stay beside corrections.",
      "Open the College page for field-by-field editing of extracted records.",
    ],
    limits: ["Fields the document does not state stay empty; marks stay private unless you opt them into an export."],
  },
  "/profile/achievements": {
    purpose:
      "Everything you built or won, in one place: hackathons with project/outcome/story, certificates and badges as resume sections, and wins/proof from Growth.",
    actions: [
      "Add a hackathon with repo, demo, team, outcome, and resume highlights — then explicitly Add to resume when it earns it.",
      "Jump to Resume → Edit for certificate/badge entries, and to Growth for brag entries and case studies.",
    ],
    limits: ["Nothing reaches your resume automatically; spectating does not count as building."],
  },
  "/profile/skills": {
    purpose:
      "What you know, with proof: add a skill (status, level, target date) and optionally the evidence that backs it, so learning, gap analysis, and the evidence ledger all agree.",
    actions: [
      "Add a skill and, in the same form, the project/certificate/link that proves it.",
      "Delete stale skills; the gap list recomputes from what remains plus feed demand.",
    ],
    limits: ["Level is your words — the app never infers proficiency from keywords."],
  },
  "/profile/experience": {
    purpose:
      "Internships, jobs, and projects as resume entries — organised here, edited in the single resume editor every export reads.",
    actions: [
      "See counts and entries at a glance, then add or edit in Resume → Edit (title, organisation/subtitle, dates, detail, proof file).",
    ],
    limits: ["Deliberately not a second editor: entries here and in Resume → Edit are the same rows."],
  },
  "/profile/goals": {
    purpose:
      "Measurable goals (applications sent, solves, commits, manual) with a period, and the companies you are actually aiming at — progress computed from recorded activity, never typed in.",
    actions: [
      "Add a goal with metric, target, and period; add target companies with tier and website.",
      "Delete a goal when it stops being true; history stays in activity/insights.",
    ],
    limits: ["Progress counts only what the app recorded; manual goals are the honest exception, labelled as such."],
  },
  "/": {
    purpose:
      "Your morning answer: what needs attention today, in order. Mission tasks, closing deadlines, follow-ups, and first-run setup — every figure read from your local database.",
    actions: [
      "Tick mission tasks as you do them; the streak and activity counts update from real ticks.",
      "Open a closing-soon role before its deadline passes.",
      "Use the first-run checklist (targets, provider, first tracked application) until it clears.",
      "Customise which widgets show via CUSTOMISE.",
    ],
    limits: [
      "Nothing here is sampled or estimated — a zero is shown as zero.",
    ],
  },
  "/notifications": {
    purpose:
      "One local inbox for everything that needs you: due reminders, applications that have gone quiet, failing sources, and agent runs waiting on your approval — built only from records already in your database.",
    actions: [
      "Filter by severity (action required / warning / info) or by kind, and open any item on its owning page.",
      "Mark reminders done right here, or mark all due reminders read in one click.",
    ],
    limits: [
      "No outbound call is made and nothing is invented: a feed that did not load says so instead of showing a fake 'all clear'.",
      "Approving or cancelling an agent run stays on Copilot; this page only surfaces it.",
    ],
  },
  "/copilot": {
    purpose:
      "An agent with audited tools that reads your data and answers questions. Reads run immediately; anything that would change your data pauses as a proposal for your approval.",
    actions: [
      "Ask it to search roles, check a deadline, summarise your pipeline, or draft next steps.",
      "Approve or reject each proposed write — nothing changes without your click (except short memory notes, deletable in Settings).",
      "Watch tool calls and steps stream in the run view.",
    ],
    limits: [
      "Needs a model provider configured in Settings, or it refuses with 409 rather than pretending.",
      "Personal details stay hidden from prompts unless you enable sharing in Settings.",
    ],
  },
  "/schedules": {
    purpose:
      "Background Copilot runs on a timetable — the same agent you would start by hand, prepared ahead of time.",
    actions: [
      "Create a schedule (what to research, when), pause or delete it.",
      "Run one immediately to preview its proposal before the timetable does.",
    ],
    limits: [
      "Every write still becomes a proposal. Nothing is ever submitted from a schedule.",
    ],
  },
  "/apps": {
    purpose:
      "A launcher for the tools you actually open: a built-in catalogue plus apps you add yourself, ranked by how often you really open them.",
    actions: [
      "Add your own apps (web URL or native scheme), categorise them, and remove stale ones.",
      "Open an app — the native scheme is tried first, the web link is the fallback.",
    ],
    limits: ["Opens are recorded when you click; frequency is never guessed."],
  },
  "/opportunities": {
    purpose:
      "Every internship, role, and competition your connectors collected, sorted by time to deadline — because that is the only ordering that costs you something to ignore.",
    actions: [
      "Search and filter by type, location, and deadline; open a role for the full detail page.",
      "On a fresh install use Set up & sync to create the public feeds and fetch them in one action, with live progress.",
      "Save or track a role from its detail page to start an application.",
    ],
    limits: [
      "Undated postings are not deleted and not shown here — they wait in Review until a human supplies a date.",
    ],
  },
  "/opportunities/": {
    purpose:
      "One posting, in full: what it asks, when it closes, how it scored against your targets, and whether it looks trustworthy — before you spend time applying.",
    actions: [
      "Read the score breakdown to see exactly why relevance ranked it here.",
      "Start tracking it as an application, or save it for later.",
      "Ask the page assistant about this specific posting.",
    ],
    limits: ["The score is computed from your Targets and the posting text — it is not a hiring prediction."],
  },
  "/eligibility": {
    purpose:
      "Paste what a posting says about who can apply, and check it against your profile fact by fact — join year, branch, CGPA, location — before you invest in the application.",
    actions: [
      "Paste the eligibility text; each rule is quoted beside the profile fact it was compared against.",
      "See unknowns left honestly unknown instead of guessed pass/fail.",
    ],
    limits: ["It can only compare what the posting actually states; unstated rules stay unknown."],
  },
  "/offer": {
    purpose:
      "Upload an offer letter for a deterministic trust read before you sign: sender/domain checks, pressure language, and fee/commitment signals.",
    actions: ["Upload a PDF or image; get a verdict with the exact phrases that drove it."],
    limits: [
      "Bytes are analysed in memory and dropped — nothing is written to the database, filesystem, or any backup.",
      "It is advice, not legal review.",
    ],
  },
  "/applications": {
    purpose:
      "Every role you are tracking, in pipeline order — applied, screening, interview, offer — with the next step and follow-up owed on each.",
    actions: [
      "Add an application manually, search the board, and filter for next steps due.",
      "Open a card's history to log touchpoints (applied, emailed, interview) and notes.",
      "Move status as replies land; the timeline remembers every step.",
    ],
  },
  "/calendar": {
    purpose:
      "Every role with a published closing date, placed on the day it closes — one month view of your real deadlines and reminders.",
    actions: ["See what closes today/week, open a day's roles, and set reminders on deadlines."],
    limits: ["Dates are read as UTC and never re-interpreted by your browser timezone."],
  },
  "/growth": {
    purpose:
      "The working surface for career work that does not fit in an application row: wins, stories, drills, contacts, offers — and the plan connecting them.",
    actions: [
      "Record wins and stories as they happen, rehearse drills, and keep contact/offer notes with the role they belong to.",
      "Every number on the page is computed from records you add.",
    ],
  },
  "/roadmap": {
    purpose:
      "Your milestones in the order you chose them, each with a definition of done — progress you can point at, not a checkbox that feels optimistic.",
    actions: [
      "Add milestones (or copy a template), tick them when their done-condition is met, and reorder the sequence.",
    ],
    limits: ["Nothing is seeded for you; an empty roadmap stays empty until you add to it."],
  },
  "/learning": {
    purpose:
      "Skills you track, grouped by where they actually are — plus the gap list computed from what the feed asks for minus what you already own.",
    actions: [
      "Add skills and mark their real status; link courses/resources as you learn them.",
      "Work the computed gap list instead of guessing what to study next.",
    ],
  },
  "/evidence": {
    purpose:
      "Every artifact you can point at — certificates, projects, resources, workspace files — grouped by the skill it supports. Proof behind every claim.",
    actions: [
      "Attach proof to skills; unsupported skills (marked done with nothing linked) stay visible as unsupported.",
      "Use this ledger when a resume bullet or gap claim needs backing.",
    ],
    limits: ["The page never invents proof; an honest 'unsupported' beats a decorative link."],
  },
  "/gap": {
    purpose:
      "Paste a job description and see which requirements you can demonstrate, which you only claim, and which are missing entirely.",
    actions: [
      "Paste a JD, read the per-requirement verdicts, and follow the coverage formula shown on the page.",
      "Add a custom skill the analyzer cannot see yet.",
    ],
    limits: ["Coverage is arithmetic over matched terms, shown with its formula — it is not a readiness score."],
  },
  "/resources": {
    purpose:
      "A library of URLs you chose to learn from — courses, articles, videos, repos, books — with status and tags.",
    actions: [
      "Save a resource, tag it to skills, and move it unread → reading → done.",
      "Tagged resources count as evidence the gap analyzer can point at.",
    ],
    limits: ["An untagged bookmark is just a bookmark; tagging is what makes it evidence."],
  },
  "/review": {
    purpose:
      "Postings that arrived without a closing date. They are not deleted and not in the live feed — they wait here until a human supplies the date.",
    actions: ["Open a queued row, supply its deadline, and it joins the live feed/Calendar."],
    limits: ["The server refuses to move a row back into the queue once dated — the date you give is the record."],
  },
  "/insights": {
    purpose:
      "Activity that was actually recorded across your connected sources — heatmap, streaks, and totals from real runs.",
    actions: ["Check your streaks and which sources actually produced rows this week."],
    limits: ["Zero is shown as zero; nothing is projected, sampled, or filled in."],
  },
  "/college": {
    purpose:
      "Your academic record from source documents: upload a marksheet/transcript and the server fills only the fields the document actually states.",
    actions: [
      "Upload a transcript; text is extracted (or OCR'd), the original is stored in Workspace, and parsed values stay beside your corrections.",
      "Edit any field — parsed and corrected values are both kept visible.",
    ],
    limits: ["Fields the document does not state stay empty; nothing is inferred from other students or semesters."],
  },
  "/hackathons": {
    purpose:
      "The full record of hackathons worth putting on a resume: where it happened, what you built, where the code lives, and the story worth telling.",
    actions: [
      "Log participation, project, result, and highlights; keep links to the work.",
      "Explicitly 'Add to resume' the ones that earned it — copy is explicit, never automatic.",
    ],
    limits: ["A hackathon reaches your resume only when you add it; spectating does not count as building."],
  },
  "/resume": {
    purpose:
      "The canonical resume document, generated from the rows you already stored — templates, ATS check, and export from one source of truth.",
    actions: [
      "Preview the live document, run the ATS check on the same HTML you would send.",
      "Export HTML/PDF/DOCX/TXT/JSON; phone and marks stay private unless you explicitly include them.",
      "Edit the underlying profile in Resume → Edit; hidden entries stay stored but never export.",
    ],
    limits: ["This page is generated, not a separate draft — edit the profile, not the preview."],
  },
  "/resume/edit": {
    purpose:
      "The one profile every resume view is generated from: sections, entries, and uploads that feed all templates and exports.",
    actions: [
      "Edit sections/entries, upload proof files, and hide entries you want stored-but-not-exported.",
    ],
    limits: ["Hidden ≠ deleted; hidden entries never reach an export."],
  },
  "/workspace": {
    purpose:
      "A drive for college work and evidence: folders, uploaded files, editable notes, an inline reader, and JD requirement matching against your stored documents.",
    actions: [
      "Upload documents into folders, read PDFs/images inline, and edit text notes in place.",
      "Paste a job description into Match to see which requirements your filed evidence covers.",
      "Ask the copilot about the opened file — it answers only from that file.",
    ],
    limits: [
      "Files the server cannot read are stored and listed as 'not examined', never shown as empty.",
    ],
  },
  "/perks": {
    purpose:
      "Student offers and discounts collected from the sources you connected, with the original link kept intact.",
    actions: ["Browse by source/category and open the publisher's page directly."],
    limits: ["Nothing is affiliate-tagged or rewritten; the link is the publisher's."],
  },
  "/targets": {
    purpose:
      "The inputs relevance scoring uses: roles, locations, and skills you are aiming at. Empty targets are shown honestly instead of fake matches.",
    actions: ["Set role/location/skill targets; watch opportunity scores react (and read the breakdown)."],
    limits: ["With no targets set, the system says so rather than pretending a role is a match."],
  },
  "/trust": {
    purpose:
      "Scam Shield: deterministic rules that score a message, sender, and domain — plus the quarantine queue where suspicious postings wait for your judgement.",
    actions: [
      "Analyse a suspicious message/domain; release or confirm-as-scam quarantined items.",
      "Block a domain so its future postings never reach the feed.",
    ],
    limits: ["Analysis is advice with the rules shown; only you can release, confirm, or block."],
  },
  "/sources": {
    purpose:
      "Every connector that feeds Opportunities: its real last success, next scheduled run, and how many rows it actually wrote.",
    actions: [
      "Add/enable/disable sources, sync now, and inspect per-source health and failures.",
      "Use Set up & sync on a fresh install to create the public student feeds in one action.",
    ],
    limits: [
      "A disabled source has no next run; a failing source keeps showing its last stored rows and says so.",
      "Adding a source never enables fetching by itself — enable + sync (or a due schedule) does.",
    ],
  },
  "/updates": {
    purpose:
      "Keep this install current: check for new commits, then back up, pull, rebuild both halves, and restart — with your data directory never replaced.",
    actions: ["Check for updates, read the changelog depth, and apply when ready."],
    limits: [
      "In-app apply is disabled unless the server was started with self-update enabled; the manual update command always works.",
    ],
  },
  "/diagnostics": {
    purpose:
      "The doctor's desk: verify report, audit log, global search, and notification history — everything that describes the installation itself.",
    actions: [
      "Run verify to prove database/schema health, search across tables, and read the audit trail of mutations.",
    ],
    limits: ["Diagnostics read state; they do not silently repair it."],
  },
  "/settings": {
    purpose:
      "How this install is wired: model provider, appearance, app-lock/password, phone access, data health, and exports. Provider keys stay on this machine.",
    actions: [
      "Configure the agent provider, theme/text size/appearance, and agent memory.",
      "Set or change the app-lock password, sign out everywhere, and copy your phone-access URL when remote mode is on.",
      "Export the database/CSV/iCalendar/audit log — reads only, they change nothing.",
    ],
    limits: ["There is no account, email, or password reset — losing the app-lock password means deleting its file as the OS user (see docs/RUNBOOK.md)."],
  },
  "/download": {
    purpose:
      "The public install landing: how to get Place Me onto a new machine (Linux/macOS/Windows) without an account or upload.",
    actions: ["Copy the one-line installer for your OS and run it; data stays local from the first minute."],
    limits: ["Nothing is uploaded anywhere; 'Local first · nothing uploaded' is the whole privacy model."],
  },
};

/** Longest-prefix lookup so detail pages (`/opportunities/<id>`) inherit their section's help. */
export function pageHelpFor(pathname: string): PageHelp | undefined {
  if (PAGE_HELP[pathname]) return PAGE_HELP[pathname];
  const prefixes = Object.keys(PAGE_HELP)
    .filter((key) => key.endsWith("/") && pathname.startsWith(key))
    .sort((a, b) => b.length - a.length);
  return prefixes.length ? PAGE_HELP[prefixes[0]] : undefined;
}
