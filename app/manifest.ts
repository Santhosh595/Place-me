import type { MetadataRoute } from "next";

/**
 * PWA manifest — makes Place Me installable on a phone (Add to Home Screen /
 * Install app) when reached over its https Tailscale origin.
 *
 * Colors match `app/globals.css` dark canvas (`#0a0a0b`); the app defaults
 * to dark (`data-theme="dark"` on `<html>`), and a light-scheme browser
 * chrome would flash white around a near-black app. Icons are rendered from
 * `app/icon.svg` by `scripts/make-pwa-icons.py`.
 */
export default function manifest(): MetadataRoute.Manifest {
  return {
    name: "Place Me",
    short_name: "Place Me",
    description:
      "Monochrome workspace for finding roles, growing skills, and shipping applications.",
    start_url: "/",
    scope: "/",
    display: "standalone",
    orientation: "portrait",
    background_color: "#0a0a0b",
    theme_color: "#0a0a0b",
    icons: [
      { src: "/icons/icon-192.png", sizes: "192x192", type: "image/png" },
      { src: "/icons/icon-512.png", sizes: "512x512", type: "image/png" },
      {
        src: "/icons/icon-maskable-512.png",
        sizes: "512x512",
        type: "image/png",
        purpose: "maskable",
      },
    ],
  };
}
