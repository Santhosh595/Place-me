"use client";

export default function GlobalError({
  error,
  reset,
}: {
  error: Error & { digest?: string };
  reset: () => void;
}) {
  return (
    <html lang="en" data-theme="dark">
      <body style={{ margin: 0, background: "#0a0a0b", color: "#f3f3f5" }}>
        <main
          style={{
            maxWidth: 720,
            margin: "0 auto",
            padding: "18vh 24px 24px",
            fontFamily: "ui-sans-serif, system-ui, sans-serif",
          }}
        >
          <p style={{ fontFamily: "ui-monospace, monospace", fontSize: 10, letterSpacing: "0.16em", textTransform: "uppercase", color: "#83838e" }}>
            Error · shell failed
          </p>
          <h1 style={{ fontSize: "clamp(2.2rem, 7vw, 4rem)", lineHeight: 1, letterSpacing: "-0.05em", margin: "16px 0 0" }}>
            Career OS could not start this screen.
          </h1>
          <p style={{ color: "#a6a6b0", lineHeight: 1.6, fontSize: 14, marginTop: 20 }}>
            The root layout failed before the workspace rendered. Retry, or reload the
            page from the server.
          </p>
          {error.message ? (
            <p style={{ border: "1px solid rgba(255,255,255,0.18)", padding: "8px 12px", fontFamily: "ui-monospace, monospace", fontSize: 11, color: "#a6a6b0", marginTop: 16 }}>
              {error.message}
              {error.digest ? ` · ${error.digest}` : ""}
            </p>
          ) : null}
          <button
            type="button"
            onClick={reset}
            style={{ marginTop: 28, height: 36, border: "1px solid #fafafa", background: "#fafafa", color: "#0a0a0b", padding: "0 14px", fontFamily: "ui-monospace, monospace", fontSize: 10, letterSpacing: "0.14em", textTransform: "uppercase", cursor: "pointer" }}
          >
            Try again
          </button>
        </main>
      </body>
    </html>
  );
}
