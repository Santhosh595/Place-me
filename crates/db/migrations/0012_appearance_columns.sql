-- Phase 4: appearance preferences the client already sends but the server did
-- not store.
--
-- `lib/appearance-client.ts` PUTs `motion`, `color_mode` and `accent`, and the
-- patch struct had no fields for the last two, so serde dropped them on the
-- floor and the choice lived only in localStorage. The consequence was
-- measured, not theorised: a reader who changed the accent on one device and
-- opened the app on another got the default, and a cleared browser lost the
-- choice entirely. The client code was correct; the server was not.
--
-- Values are nullable so an absent preference is distinct from "reset to the
-- default", which is what lets the client's own rule (absent means keep the
-- local value, not "reset it") be honoured on the server too.

ALTER TABLE user_preferences ADD COLUMN color_mode TEXT;
ALTER TABLE user_preferences ADD COLUMN accent TEXT;
