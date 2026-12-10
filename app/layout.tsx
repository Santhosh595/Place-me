import type { Metadata, Viewport } from "next";
import { Geist, Geist_Mono } from "next/font/google";
import "./globals.css";
import { AppShell } from "@/components/shell/app-shell";
import { ThemeScript } from "@/components/shell/theme-script";
import { AppearanceScript } from "@/components/shell/appearance-script";
import { AppearanceRuntime } from "@/components/shell/appearance-runtime";
import { ServiceWorker } from "@/components/shell/service-worker";

const geist = Geist({
  subsets: ["latin"],
  variable: "--font-geist",
  display: "swap",
});

const geistMono = Geist_Mono({
  subsets: ["latin"],
  variable: "--font-geist-mono",
  display: "swap",
});

export const metadata: Metadata = {
  title: "Place Me",
  description: "Monochrome workspace for finding roles, growing skills, and shipping applications.",
  applicationName: "Place Me",
  appleWebApp: {
    capable: true,
    title: "Place Me",
    statusBarStyle: "black-translucent",
  },
  icons: {
    icon: "/icons/icon-192.png",
    apple: "/icons/apple-touch-icon.png",
  },
};

/**
 * `viewportFit: "cover"` lets content flow into the notch/Dynamic Island
 * area; globals.css then pads the shell with `env(safe-area-inset-*)`.
 * `themeColor` matches the dark canvas so installed-PWA chrome blends in.
 * (Separate `viewport` export: Next 15 no longer accepts these in metadata.)
 */
export const viewport: Viewport = {
  width: "device-width",
  initialScale: 1,
  viewportFit: "cover",
  themeColor: "#0a0a0b",
};

export default function RootLayout({ children }: { children: React.ReactNode }) {
  return (
    <html lang="en" data-theme="dark" suppressHydrationWarning>
      <head>
        <ThemeScript />
        <AppearanceScript />
      </head>
      <body className={`${geist.variable} ${geistMono.variable} grain min-h-[100dvh] antialiased`}>
        <div className="wallpaper-layer" aria-hidden />
        <AppearanceRuntime />
        <ServiceWorker />
        <AppShell>{children}</AppShell>
      </body>
    </html>
  );
}
