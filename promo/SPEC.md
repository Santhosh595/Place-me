# SPEC — Place Me Promo Film (Storyline 1: The Scam Trap → Total Clarity)

GOAL:    A production-level 28-second promo video explaining Place Me. Hooks immediately with a high-stakes scam offer caught red-handed, proves Place Me is an all-in-one local-first job search engine, and finishes with a memorable 1-line curl install.
OUTPUT:  HyperFrames, 1920×1080, 30 fps
TIME:    28.0 s × 30 = 840 frames.
AUDIO:   112 BPM driving synth bed, sub-bass impact on quarantine slam, snappy mechanical clicks on interactions, whoosh scene transitions.

LOOK:
  Ground: Obsidian dark #09090b (--canvas)
  Surfaces: #141417, borders rgba(255,255,255,0.08)
  Ink: Primary #fafafa, Muted #a1a1aa, Subtle #71717a
  Accents: Danger Crimson #ef4444 (Scam/Quarantine), Emerald #10b981 (Verified/Safe), Violet/Cyan subtle glows.
  Typography: Inter 700/800 for high-impact titles (56–96px), JetBrains Mono for metrics and commands.

SCENE BREAKDOWN (840 frames / 28.0s):
  1. 0.0s – 4.5s (Frames 0–135) [s1-trap.html]:
     The Scam Trap & Quarantine. Suspicious $55/hr Python intern asking for $150 deposit appears prominent (70% frame). Warning pulse at 1.1s. Heavy QUARANTINED stamp slams at 1.6s with red shockwave and sub-bass slam. Audio: slam.wav @ 1.6s, pop.wav @ 2.4s.
  2. 4.5s – 9.0s (Frames 135–270) [s2-feed.html]:
     Real Feeds, Verified Signal. Clean workspace shell. 19 active connector feeds badge. Clean opportunities stream in (Himalayas, Devfolio, RemoteOK). Micro1 ML Engineer verified with emerald shield. Headline: "19 live feeds. Zero sponsored noise." Audio: whoosh.wav @ 4.5s, click.wav @ 6.2s.
  3. 9.0s – 14.5s (Frames 270–435) [s3-pipeline.html]:
     Kanban Pipeline & Deadline. 5 active columns: Wishlist, Applied, Assessment, Interview, Offer. Animated cursor drags ML Engineer into Applied, then Interview. Deadline tag triggers: "Closes in 4 days · Synced to calendar". Audio: click.wav @ 10.2s, pop.wav @ 12.0s.
  4. 14.5s – 20.0s (Frames 435–600) [s4-match.html]:
     Local Resume Match & Privacy. Split scan view: JD Requirements vs Profile Skills. Matched skills light up emerald, untracked skills added to local learning plan. Privacy guarantee: "100% Local SQLite · 0 bytes sent to cloud". Audio: whoosh.wav @ 14.5s, click.wav @ 16.5s.
  5. 20.0s – 28.0s (Frames 600–840) [s5-end.html]:
     Kinetic Claim & End Card. Kinetic reveal: "Your whole job search. One private workspace." Animated Place Me geometric mark lockup. 1-line curl install CTA displayed large and held for 4.5s. Audio: pop.wav @ 20.8s, click.wav @ 23.5s.

QA CRITERIA:
  - 0 lint errors via `npx hyperframes check`
  - Exactly 28.00s @ 30fps (840 frames)
  - Text scales ≥28px at 1080p, no tiny unreadable widgets
  - No empty dark void; balanced frame composition
