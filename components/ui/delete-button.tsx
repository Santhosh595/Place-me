"use client";

import { Trash } from "@phosphor-icons/react";
import { cn } from "@/lib/utils";

export function DeleteButton({
  label,
  onClick,
  disabled,
  className,
}: {
  label: string;
  onClick: () => void;
  disabled?: boolean;
  className?: string;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      disabled={disabled}
      aria-label={label}
      title={label}
      className={cn("uiverse-delete", className)}
    >
      <Trash className="delete-icon" size={11} weight="bold" aria-hidden />
    </button>
  );
}
