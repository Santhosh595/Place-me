export const SITES = [
  {
    id: "greenhouse",
    label: "Greenhouse",
    hosts: ["boards.greenhouse.io", "job-boards.greenhouse.io", "boards.eu.greenhouse.io"],
    submitSupported: true,
  },
  {
    id: "lever",
    label: "Lever",
    hosts: ["jobs.lever.co", "jobs.eu.lever.co"],
    submitSupported: true,
  },
  {
    id: "ashby",
    label: "Ashby",
    hosts: ["jobs.ashbyhq.com"],
    submitSupported: true,
  },
  {
    id: "workday",
    label: "Workday",
    hosts: ["myworkdayjobs.com"],
    wildcard: true,
    submitSupported: false,
  },
];

export function siteById(id) {
  return SITES.find((site) => site.id === id);
}

export function siteAllows(site, raw) {
  let url;
  try {
    url = new URL(raw);
  } catch {
    return false;
  }
  if (url.protocol !== "https:") return false;
  if (url.username || url.password) return false;
  const host = url.hostname.toLowerCase();
  return site.hosts.some((allowed) => host === allowed || (site.wildcard && host.endsWith(`.${allowed}`)));
}

export function requireSiteUrl(siteId, raw) {
  const site = siteById(siteId);
  if (!site) throw new Error("unknown site");
  if (!siteAllows(site, raw)) {
    throw new Error(`${site.label} did not allow that URL`);
  }
  return new URL(raw).href;
}

export function publicSites() {
  return SITES.map(({ id, label, submitSupported }) => ({ id, label, submitSupported }));
}
