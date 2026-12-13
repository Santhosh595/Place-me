-- Home country chosen on first run (Profile -> Basics / first-run tour).
-- ISO 3166-1 alpha-2 code into `crates/core/src/regions.rs`. Nullable on
-- purpose: NULL means "not chosen yet". Existing installs keep NULL and
-- behave exactly as the legacy India-first default -- relabelling them
-- IN silently would misstate a choice nobody made.
ALTER TABLE profile ADD COLUMN home_country TEXT;
