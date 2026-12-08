import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { DeleteButton } from "@/components/ui/delete-button";
import { Checkbox, Field, FormError, FormNotice, Input } from "@/components/ui/form";
import { Badge, Button, EmptyState, ErrorNote, Stat } from "@/components/ui/kit";
import { ActivityHeatmap } from "@/components/ui/activity-heatmap";

describe("form controls", () => {
  it("renders a labelled input with its hint", () => {
    render(
      <Field label="Email" hint="We never expose this">
        <Input aria-label="Email address" />
      </Field>,
    );

    expect(screen.getByText("Email")).toBeTruthy();
    expect(screen.getByText("We never expose this")).toBeTruthy();
    expect(screen.getByLabelText("Email address")).toBeTruthy();
  });

  it("renders checkbox label and forwards changes", () => {
    const onChange = vi.fn();
    render(<Checkbox label="Share details" onChange={onChange} />);

    const input = screen.getByLabelText("Share details");
    fireEvent.click(input);
    expect(onChange).toHaveBeenCalledOnce();
  });

  it("exposes error and notice live-region roles", () => {
    render(
      <>
        <FormError>Something failed</FormError>
        <FormNotice>Saved locally</FormNotice>
      </>,
    );

    expect(screen.getByRole("alert").textContent).toBe("Something failed");
    expect(screen.getByRole("status").textContent).toBe("Saved locally");
  });
});

describe("kit components", () => {
  it("renders button click and disabled state", () => {
    const onClick = vi.fn();
    const { rerender } = render(<Button onClick={onClick}>Save</Button>);

    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    expect(onClick).toHaveBeenCalledOnce();

    rerender(
      <Button disabled onClick={onClick}>
        Save
      </Button>,
    );
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    expect(onClick).toHaveBeenCalledOnce();
    expect(screen.getByRole("button", { name: "Save" })).toHaveProperty("disabled", true);
  });

  it("renders badge, stat, empty, and error states", () => {
    render(
      <>
        <Badge>Ready</Badge>
        <Stat value="12" label="Roles" hint="Saved this week" />
        <EmptyState title="Nothing here yet" body="Sync a source to begin." />
        <ErrorNote title="Could not load" detail="The backend is unreachable." />
      </>,
    );

    expect(screen.getByText("Ready")).toBeTruthy();
    expect(screen.getByText("12")).toBeTruthy();
    expect(screen.getByText("Roles")).toBeTruthy();
    expect(screen.getByText("Nothing here yet")).toBeTruthy();
    expect(screen.getByText("Could not load")).toBeTruthy();
    expect(screen.getByText("The backend is unreachable.")).toBeTruthy();
  });
});

describe("delete button", () => {
  it("uses its label for accessible name, title, and click handling", () => {
    const onClick = vi.fn();
    render(<DeleteButton label="Delete role" onClick={onClick} />);

    const button = screen.getByRole("button", { name: "Delete role" });
    expect(button.getAttribute("title")).toBe("Delete role");
    fireEvent.click(button);
    expect(onClick).toHaveBeenCalledOnce();
  });
});

describe("activity heatmap", () => {
  it("renders nothing for empty data", () => {
    const { container } = render(<ActivityHeatmap days={[]} />);
    expect(container.firstChild).toBeNull();
  });

  it("renders dated cells with totals", () => {
    render(
      <ActivityHeatmap
        days={[
          { date: "2026-01-05", total: 2, perSource: [["manual", 2]] },
          { date: "2026-01-06", total: 0, perSource: [] },
        ]}
        showMonths={false}
      />,
    );

    expect(screen.getByTitle("2026-01-05 · 2")).toBeTruthy();
    expect(screen.getByTitle("2026-01-06 · 0")).toBeTruthy();
  });
});
