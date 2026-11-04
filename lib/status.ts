export const APPLICATION_STATUSES = [
  { value: "wishlist", label: "Wishlist" },
  { value: "applied", label: "Applied" },
  { value: "oa", label: "Online assessment" },
  { value: "interview", label: "Interview" },
  { value: "offer", label: "Offer" },
  { value: "rejected", label: "Rejected" },
  { value: "withdrawn", label: "Withdrawn" },
] as const;

export type ApplicationStatus = (typeof APPLICATION_STATUSES)[number]["value"];

export function applicationStatusLabel(status: string): string {
  return APPLICATION_STATUSES.find((item) => item.value === status)?.label ?? status;
}

export const APPLICATION_COLUMNS: { id: string; label: string; match: string[] }[] = [
  { id: "wishlist", label: "Wishlist", match: ["wishlist", "saved"] },
  { id: "applied", label: "Applied", match: ["applied"] },
  { id: "assessment", label: "Assessment", match: ["oa", "online-assessment", "assessment"] },
  { id: "interview", label: "Interview", match: ["interview", "interviewing"] },
  { id: "offer", label: "Offer", match: ["offer"] },
  { id: "closed", label: "Closed", match: ["rejected", "withdrawn"] },
];

export function applicationColumn(status: string): string {
  const key = status.toLowerCase().replace(/[_\s]+/g, "-");
  return APPLICATION_COLUMNS.find((column) => column.match.includes(key))?.id ?? "wishlist";
}
