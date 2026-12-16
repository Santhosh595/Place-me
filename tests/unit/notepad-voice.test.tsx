import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { appendSpokenText, NotepadPanel } from "@/components/notepad/notepad-panel";

class MockRecognition {
  lang = "";
  continuous = false;
  interimResults = false;
  onresult: ((e: { results: ArrayLike<ArrayLike<{ transcript: string }>> }) => void) | null = null;
  onerror: (() => void) | null = null;
  onend: (() => void) | null = null;
  start = vi.fn();
  stop = vi.fn();
}

let recognition: MockRecognition;

beforeEach(() => {
  localStorage.setItem(
    "placeme-notepad-settings:v1",
    JSON.stringify({ enabled: true, provider: "local", apiKeyHint: null, baseUrl: "", model: "test" }),
  );
  recognition = new MockRecognition();
  Object.defineProperty(window, "SpeechRecognition", {
    configurable: true,
    writable: true,
    value: function MockSpeechRecognition() { return recognition; },
  });
});

describe("appendSpokenText", () => {
  it("adds a single separating space and keeps existing text", () => {
    expect(appendSpokenText("", "hello")).toBe("hello");
    expect(appendSpokenText("first", "second")).toBe("first second");
    expect(appendSpokenText("first ", "second")).toBe("first second");
    expect(appendSpokenText("first", "  ")).toBe("first");
  });
});

describe("notepad voice input", () => {
  it("inserts the recognised transcript into the current note", async () => {
    render(<NotepadPanel />);
    fireEvent.click(screen.getByLabelText("Open notepad (Win+N)"));

    fireEvent.click(await screen.findByLabelText("Start voice input"));
    expect(recognition.start).toHaveBeenCalledTimes(1);
    expect(recognition.continuous).toBe(true);

    act(() => {
      recognition.onresult?.({ results: [[{ transcript: "find my next role" }]] });
    });

    const note = await screen.findByLabelText("Note text") as HTMLTextAreaElement;
    await waitFor(() => expect(note.value).toBe("find my next role"));
  });

  it("disables the mic when the browser has no speech recognition", async () => {
    Object.defineProperty(window, "SpeechRecognition", { configurable: true, value: undefined });
    Object.defineProperty(window, "webkitSpeechRecognition", { configurable: true, value: undefined });

    render(<NotepadPanel />);
    fireEvent.click(screen.getByLabelText("Open notepad (Win+N)"));

    const mic = await screen.findByLabelText("Start voice input") as HTMLButtonElement;
    expect(mic.disabled).toBe(true);
    expect(screen.getByText("voice input unavailable in this browser")).toBeTruthy();
  });
});
