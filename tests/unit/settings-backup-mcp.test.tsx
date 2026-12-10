import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { BackupPanel } from "@/components/settings/backup-panel";
import { McpPanel } from "@/components/settings/mcp-panel";

function jsonResponse(status: number, body: unknown): Response {
  return {
    ok: status >= 200 && status < 300,
    status,
    statusText: "",
    json: async () => body,
    headers: { get: () => null },
    text: async () => JSON.stringify(body),
  } as unknown as Response;
}

type Handler = (url: string, init?: RequestInit) => Response | Promise<Response>;

function stubFetch(handler: Handler) {
  const calls: Array<{ url: string; init?: RequestInit }> = [];
  const fetchMock = vi.fn(async (input: string, init?: RequestInit) => {
    const url = String(input);
    calls.push({ url, init });
    return handler(url, init);
  });
  vi.stubGlobal("fetch", fetchMock);
  return { calls, fetchMock };
}

const BACKUP_DISCONNECTED = {
  hasCredentials: false,
  connected: false,
  accountEmail: null,
  cadence: "weekly",
  lastBackupAt: null,
  lastBackupFile: null,
  lastError: null,
  pendingRestore: null,
};

const MCP_OFF = {
  enabled: false,
  publicOrigin: null,
  endpointUrl: "http://127.0.0.1:4000/mcp",
  localEndpointUrl: "http://127.0.0.1:4000/mcp",
  toolCount: 2,
  tools: ["list_skills", "list_opportunities"],
  stdioConfig: { mcpServers: { "place-me": { command: "place-me", args: ["mcp"] } } },
  httpConfig: { mcpServers: { "place-me": { url: "http://127.0.0.1:4000/mcp" } } },
  authHeaderExample: "Authorization: Bearer <your PLACE_ME_MCP_TOKEN>",
};

describe("Settings → Backup panel", () => {
  beforeEach(() => {
    vi.unstubAllGlobals();
  });

  it("shows the Google setup steps and disables connect until credentials exist", async () => {
    stubFetch((url) => {
      if (url.includes("/settings/backup/list")) return jsonResponse(200, { files: [] });
      if (url.includes("/settings/backup")) return jsonResponse(200, BACKUP_DISCONNECTED);
      return jsonResponse(404, {});
    });
    render(<BackupPanel />);

    expect(await screen.findByText(/One-time Google setup/i)).toBeTruthy();
    expect(screen.getAllByText(/Desktop app/i).length).toBeGreaterThan(0);
    const connect = await screen.findByRole("button", { name: /Connect Google Drive/i });
    expect((connect as HTMLButtonElement).disabled).toBe(true);
    expect(screen.getByText(/not set up/i)).toBeTruthy();
  });

  it("saves credentials with the cadence and clears the fields afterwards", async () => {
    let savedBody: unknown = null;
    stubFetch((url, init) => {
      if (url.includes("/settings/backup") && init?.method === "POST") {
        savedBody = JSON.parse(String(init.body));
        return jsonResponse(200, { ...BACKUP_DISCONNECTED, hasCredentials: true });
      }
      if (url.includes("/settings/backup/list")) return jsonResponse(200, { files: [] });
      if (url.includes("/settings/backup")) return jsonResponse(200, BACKUP_DISCONNECTED);
      return jsonResponse(404, {});
    });
    render(<BackupPanel />);

    const idInput = await screen.findByLabelText(/Google client ID/i);
    fireEvent.change(idInput, { target: { value: "123.apps.googleusercontent.com" } });
    const secretInput = await screen.findByLabelText(/Google client secret/i);
    fireEvent.change(secretInput, { target: { value: "GOCSPX-secret" } });
    fireEvent.click(screen.getByRole("button", { name: /Save backup settings/i }));

    await waitFor(() => expect(savedBody).toBeTruthy());
    expect(savedBody).toMatchObject({
      googleClientId: "123.apps.googleusercontent.com",
      googleClientSecret: "GOCSPX-secret",
      cadence: "weekly",
    });
    await waitFor(() => {
      expect((idInput as HTMLInputElement).value).toBe("");
    });
  });

  it("requires matching passphrases before backing up", async () => {
    stubFetch((url) => {
      if (url.includes("/settings/backup/list")) return jsonResponse(200, { files: [] });
      if (url.includes("/settings/backup")) {
        return jsonResponse(200, { ...BACKUP_DISCONNECTED, hasCredentials: true, connected: true, accountEmail: "you@example.com" });
      }
      return jsonResponse(404, {});
    });
    render(<BackupPanel />);

    const pass = await screen.findByLabelText(/Backup passphrase/i);
    const confirm = screen.getByLabelText(/Repeat passphrase/i);
    fireEvent.change(pass, { target: { value: "long-enough-1" } });
    fireEvent.change(confirm, { target: { value: "different-2" } });
    const button = screen.getByRole("button", { name: /Back up to Drive now/i }) as HTMLButtonElement;
    expect(button.disabled).toBe(true);

    fireEvent.change(confirm, { target: { value: "long-enough-1" } });
    expect(button.disabled).toBe(false);
  });
});

describe("Settings → MCP panel", () => {
  beforeEach(() => {
    vi.unstubAllGlobals();
  });

  it("explains how to enable MCP when the endpoint is off, without ever showing a token", async () => {
    stubFetch((url) => {
      if (url.includes("/settings/mcp")) return jsonResponse(200, MCP_OFF);
      return jsonResponse(404, {});
    });
    const { container } = render(<McpPanel />);

    expect(await screen.findByText(/The MCP endpoint is off/i)).toBeTruthy();
    expect(screen.getByText(/PLACE_ME_MCP_TOKEN/)).toBeTruthy();
    expect(container.textContent).toContain("openssl rand -hex 32");
    expect(container.textContent).not.toContain("Bearer sk-");
    expect(screen.getAllByText(/read-only tools/i).length).toBeGreaterThan(0);
  });

  it("shows the cloud endpoint and redacted header when a public origin exists", async () => {
    stubFetch((url) => {
      if (url.includes("/settings/mcp")) {
        return jsonResponse(200, {
          ...MCP_OFF,
          enabled: true,
          publicOrigin: "https://pc.example.ts.net",
          endpointUrl: "https://pc.example.ts.net/mcp",
        });
      }
      return jsonResponse(404, {});
    });
    const { container } = render(<McpPanel />);

    expect(await screen.findByText("https://pc.example.ts.net/mcp")).toBeTruthy();
    expect(container.textContent).toContain("<your PLACE_ME_MCP_TOKEN>");
    expect(screen.getAllByText(/read-only tools|list_skills/).length).toBeGreaterThan(0);
  });
});
