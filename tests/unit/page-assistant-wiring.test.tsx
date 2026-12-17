import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { AutoPageAssistant } from "@/components/agent/auto-page-assistant";

const mocks = vi.hoisted(() => ({ path: "/settings" }));
vi.mock("next/navigation", () => ({ usePathname: () => mocks.path }));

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

let lastAsk: { page: string; message: string; context: string } | null = null;

beforeEach(() => {
  mocks.path = "/settings";
  lastAsk = null;
  vi.stubGlobal("fetch", vi.fn(async (input: string, init?: RequestInit) => {
    const url = String(input);
    if (url.includes("/agent/settings")) {
      return jsonResponse(200, { activeProviderId: "local", externalConsent: false });
    }
    if (url.includes("/agent/providers")) {
      return jsonResponse(200, [{ id: "local", label: "Local", model: "test-model", isLocal: true }]);
    }
    if (url.includes("/agent/page")) {
      lastAsk = JSON.parse(String(init?.body)) as typeof lastAsk;
      return jsonResponse(200, { page: lastAsk?.page, reply: "ok", model: "test-model", finishReason: "stop" });
    }
    return jsonResponse(404, {});
  }));
});

describe("AutoPageAssistant", () => {
  it("mounts on backend page keys but not on unmapped routes", () => {
    const mapped = render(<AutoPageAssistant />);
    expect(screen.getByRole("button", { name: "Ask this page" })).toBeTruthy();
    mapped.unmount();

    mocks.path = "/profile";
    const unmapped = render(<AutoPageAssistant />);
    expect(screen.queryByRole("button", { name: "Ask this page" })).toBeNull();
    unmapped.unmount();
  });

  it("sends visible main text as context, capped at 12,000 chars", async () => {
    mocks.path = "/settings";
    const longText = "visible ".repeat(3000);
    render(
      <>
        <main id="content">{longText}</main>
        <AutoPageAssistant />
      </>,
    );

    fireEvent.click(screen.getByRole("button", { name: "Ask this page" }));
    const question = await screen.findByLabelText("Your question");
    await waitFor(() => expect((question as HTMLTextAreaElement).disabled).toBe(false));

    fireEvent.change(question, { target: { value: "What next?" } });
    fireEvent.click(screen.getByRole("button", { name: "Ask" }));

    await waitFor(() => expect(lastAsk).not.toBeNull());
    expect(lastAsk?.page).toBe("settings");
    expect(lastAsk?.message).toBe("What next?");
    expect(lastAsk?.context).toHaveLength(12_000);
    expect(lastAsk?.context.startsWith("visible")).toBe(true);
  });
});
