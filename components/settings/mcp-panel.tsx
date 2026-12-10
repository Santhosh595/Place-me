"use client";

import { useState } from "react";
import { Check, Copy, PlugsConnected } from "@phosphor-icons/react";
import { api, describeError } from "@/lib/api";
import { useResource } from "@/lib/use-resource";
import { Badge, Button, Panel, PanelHead, Skeleton } from "@/components/ui/kit";
import { FormError } from "@/components/ui/form";

/**
 * Settings → MCP: is the MCP server on, where is it, and what does a
 * connector need?
 *
 * The endpoint (`POST /mcp`) and its own `PLACE_ME_MCP_TOKEN` gate
 * already exist; this panel is the surface that was missing. The
 * token value is never returned by the API — snippets here use the
 * `<your PLACE_ME_MCP_TOKEN>` placeholder, exactly like every other
 * secret in this app. Cloud connectors (Claude.ai, ChatGPT) can only
 * reach this machine through a public HTTPS origin (phone-setup
 * publish / Tailscale Serve); when none is configured the panel says
 * so instead of handing out a loopback URL that cannot work there.
 */
export function McpPanel() {
  const status = useResource(() => api.mcpStatus());
  const [copied, setCopied] = useState<string | null>(null);

  async function copy(label: string, text: string) {
    try {
      await navigator.clipboard.writeText(text);
      setCopied(label);
      window.setTimeout(() => {
        setCopied((current) => (current === label ? null : current));
      }, 2000);
    } catch {
      setCopied(null);
    }
  }

  const data = status.data;

  return (
    <Panel id="settings-mcp">
      <PanelHead
        label="MCP server"
        action={
          data ? (
            <Badge tone={data.enabled ? "solid" : "quiet"}>
              {data.enabled ? `on · ${data.toolCount} tools` : "off"}
            </Badge>
          ) : null
        }
      />
      <div className="flex flex-col gap-4 p-4">
        {status.loading ? (
          <Skeleton className="h-24 w-full" />
        ) : status.error ? (
          <FormError>{describeError(status.error)}</FormError>
        ) : data ? (
          <>
            <p className="text-[11px] leading-relaxed text-ink-3">
              Place Me exposes its read-only tools (opportunities, skills, applications,
              profile, and more) over MCP, so Claude, ChatGPT, Cursor, or Claude Code
              can look — never write. The server is on this machine; cloud services
              reach it only through a public HTTPS address.
            </p>

            {!data.enabled ? (
              <div className="border border-line p-3">
                <p className="text-[12px] font-medium text-ink">The MCP endpoint is off</p>
                <p className="mt-1 text-[11.5px] leading-relaxed text-ink-2">
                  Set a token and restart Place Me:
                </p>
                <CodeBlock
                  label="Enable MCP"
                  text={"PLACE_ME_MCP_TOKEN=$(openssl rand -hex 32)\n# add that line to .env, then restart Place Me"}
                  copied={copied === "enable"}
                  onCopy={() => void copy("enable", "PLACE_ME_MCP_TOKEN=$(openssl rand -hex 32)")}
                />
                <p className="text-[11.5px] leading-relaxed text-ink-2">
                  The token is separate from your app-lock password and API key, so
                  either can be revoked alone. Change it in <code className="font-mono">.env</code> and
                  restart; this page never shows the value.
                </p>
              </div>
            ) : null}

            <div className="flex flex-col gap-3">
              <div>
                <p className="font-mono text-[10px] uppercase tracking-[0.14em] text-ink-3">
                  Endpoint for cloud connectors (Claude.ai / ChatGPT)
                </p>
                {data.publicOrigin ? (
                  <>
                    <CodeBlock
                      label="Cloud endpoint"
                      text={data.endpointUrl}
                      copied={copied === "cloud"}
                      onCopy={() => void copy("cloud", data.endpointUrl)}
                    />
                    <p className="text-[11.5px] leading-relaxed text-ink-2">
                      Add it in the connector settings with this header:
                    </p>
                    <CodeBlock
                      label="Auth header"
                      text={data.authHeaderExample}
                      copied={copied === "auth"}
                      onCopy={() => void copy("auth", data.authHeaderExample)}
                    />
                  </>
                ) : (
                  <p className="mt-1 text-[11.5px] leading-relaxed text-ink-2">
                    No public address is configured, so cloud services cannot reach this
                    machine yet. Publish one first — Settings → Phone access (Tailscale
                    Serve) with an app-lock password set — then this panel will show
                    the <span className="font-mono">https://…/mcp</span> URL to paste.
                    Local clients can use the loopback URL below today.
                  </p>
                )}
              </div>

              <div>
                <p className="font-mono text-[10px] uppercase tracking-[0.14em] text-ink-3">
                  HTTP config (Claude Code, Cursor, any MCP client)
                </p>
                <CodeBlock
                  label="HTTP client config"
                  text={JSON.stringify(data.httpConfig, null, 2)}
                  copied={copied === "http"}
                  onCopy={() => void copy("http", JSON.stringify(data.httpConfig, null, 2))}
                />
              </div>

              <div>
                <p className="font-mono text-[10px] uppercase tracking-[0.14em] text-ink-3">
                  Local stdio config (no token, no network)
                </p>
                <CodeBlock
                  label="stdio config"
                  text={JSON.stringify(data.stdioConfig, null, 2)}
                  copied={copied === "stdio"}
                  onCopy={() => void copy("stdio", JSON.stringify(data.stdioConfig, null, 2))}
                />
                <p className="text-[11.5px] leading-relaxed text-ink-2">
                  Or print it any time with <code className="font-mono">place-me mcp --print-config</code>.
                  Loopback HTTP endpoint: <span className="font-mono">{data.localEndpointUrl}</span>
                </p>
              </div>

              <div>
                <p className="font-mono text-[10px] uppercase tracking-[0.14em] text-ink-3">
                  What a connector can do ({data.toolCount} read-only tools)
                </p>
                <ul className="mt-1 flex flex-wrap gap-1.5">
                  {data.tools.map((tool) => (
                    <li key={tool}>
                      <span className="inline-block border border-line px-2 py-0.5 font-mono text-[10px] text-ink-2">
                        {tool}
                      </span>
                    </li>
                  ))}
                </ul>
                <p className="mt-2 flex items-start gap-1.5 text-[11.5px] leading-relaxed text-ink-2">
                  <PlugsConnected size={13} className="mt-0.5 shrink-0 text-ink-3" aria-hidden />
                  Steps for a cloud connector: 1) set the token and restart, 2) publish
                  a public HTTPS address above, 3) paste the URL + auth header into
                  Claude / ChatGPT connector settings, 4) ask it to list your skills or
                  closing-soon roles to confirm.
                </p>
              </div>
            </div>
          </>
        ) : null}
      </div>
    </Panel>
  );
}

function CodeBlock({
  label,
  text,
  copied,
  onCopy,
}: {
  label: string;
  text: string;
  copied: boolean;
  onCopy: () => void;
}) {
  return (
    <div className="mt-1.5 flex items-start gap-2">
      <pre className="min-w-0 flex-1 overflow-x-auto border border-line bg-surface px-3 py-2 font-mono text-[11px] leading-relaxed text-ink-2">
        {text}
      </pre>
      <Button type="button" variant="quiet" onClick={onCopy} aria-label={`Copy ${label}`}>
        {copied ? <Check size={12} aria-hidden /> : <Copy size={12} aria-hidden />}
        {copied ? "Copied" : "Copy"}
      </Button>
    </div>
  );
}
