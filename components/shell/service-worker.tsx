"use client";

import { useEffect } from "react";

/**
 * Registers `/sw.js` in production secure contexts only.
 *
 * Service workers require a secure context (https or localhost) and are
 * disabled under `next dev`'s HMR anyway — registering there only adds
 * stale-chunk confusion. On update, the waiting worker activates and the
 * page reloads once so the phone never runs half-old/half-new code after
 * `update.sh` rebuilds on the laptop. A mismatch flag keeps that reload
 * from looping if the new worker somehow fails to take over.
 */
export function ServiceWorker() {
  useEffect(() => {
    if (process.env.NODE_ENV !== "production") return;
    if (!("serviceWorker" in navigator)) return;
    if (!window.isSecureContext) return;

    let reloading = false;
    navigator.serviceWorker
      .register("/sw.js")
      .then((registration) => {
        registration.addEventListener("updatefound", () => {
          const installing = registration.installing;
          if (!installing) return;
          installing.addEventListener("statechange", () => {
            if (installing.state !== "installed") return;
            if (!navigator.serviceWorker.controller || reloading) return;
            reloading = true;
            try {
              if (sessionStorage.getItem("place-me-sw-reloaded") === "1") return;
              sessionStorage.setItem("place-me-sw-reloaded", "1");
            } catch {
              /* storage blocked: reload anyway, once is enough */
            }
            window.location.reload();
          });
        });
      })
      .catch(() => {
        /* A failed registration must never break the app. */
      });
  }, []);

  return null;
}
