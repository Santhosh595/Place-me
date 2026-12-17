# Phone access (Tailscale Serve + PWA)

Your laptop stays the only server. Your phone is a secure window into it:

```
PHONE ── Tailscale VPN (your account only) ──► https://<pc>.<tailnet>.ts.net
                                                   │  Tailscale Serve (HTTPS)
LAPTOP ──────────────────────────────────────► Next.js 127.0.0.1:<port>
                                                   │  /api rewrite (loopback)
                                                Rust API 127.0.0.1:<port> ── SQLite on laptop
```

The database, uploads, and provider keys never leave the laptop. When the
laptop is asleep or Place Me is stopped, the phone shows an "unreachable"
page — that is correct behaviour, not data loss.

**Never** use `tailscale funnel` or router port-forwarding for this: those
publish the app to the whole internet, where the app-lock password is the
only thing standing in the way. Serve keeps it inside your private tailnet.

## One-time setup — the Settings wizard

Everything below is automated by **Settings → Phone access**. The card
shows five steps, each lit only when detected on this machine:

1. **Password or API key** — set the app-lock credential in Settings →
   Security (a 4–6 digit PIN, or a password of 12+ characters). Required first: the server refuses a public
   address without authentication, and the wizard enforces the same order.
2. **Install** — one click. The app downloads Tailscale with your OS
   installer and you approve the elevation prompt: Windows verifies the MSI
   signature, macOS verifies the signed `.pkg` before `installer`, and Linux
   uses `pkexec` with the signed apt repository.
3. **Sign in** — one click opens Tailscale's sign-in page in your browser.
   Sign in with your own free account; Place Me never sees the password.
   (First time only, Serve must be enabled once on the tailnet — Tailscale
   shows that page during sign-in; approve it there.)
4. **Publish** — one click. The app runs `tailscale serve` against the
   frontend port recorded by `run.sh`/`run.ps1`, saves the resulting
   `https://<pc>.<tailnet>.ts.net` address to `public-origin.json` in the
   data directory, and applies it live — no restart, no `.env` editing.
5. **On your phone** — install the Tailscale app, sign in with the same
   account, keep its VPN on, open the address, log in with the app-lock
   password, then install: Android/Chrome shows an *Install* prompt; iOS
   Safari needs Share → **Add to Home Screen**. The wizard's notification
   button asks that browser for permission (delivery arrives in a later
   version; permission lives only in that browser — open Settings on the
   phone to grant it there).

"Turn off phone access" in the same card unpublishes and clears the saved
address. Setting `PLACE_ME_PUBLIC_ORIGIN` in the environment still works
and takes precedence; the card then says the address is environment-managed.

Still useful by hand (the wizard runs exactly these):

```bash
tailscale status           # signed in? this machine's name?
tailscale serve status     # published? which local port?
tailscale serve --bg --https=443 http://127.0.0.1:<frontend-port>
tailscale serve reset      # unpublish
```

Optional ACL in the Tailscale admin console → Access Controls, restrict
this machine so only your user/phone can reach port 443, e.g.:

```json
{
  "acls": [
    { "action": "accept", "src": ["you@example.com"], "dst": ["<laptop-hostname>:443"] }
  ]
}
```

Harden the Tailscale account itself (it becomes the root of trust): MFA on
the identity provider, device approval ON, key expiry ON, Tailscale SSH OFF
unless you actually use it.

## Security model (three layers)

| Layer | Stops |
|---|---|
| Tailscale account + device approval | Anyone not signed into *your* tailnet cannot even connect |
| Serve HTTPS (auto certificate) | Snooping on whatever network the phone is on |
| Place Me app-lock (4–6 digit PIN or 12+ char password, lockout, 45-min idle timeout) | A lost/unlocked phone, or anyone already on your tailnet |

Plus: the backend and frontend bind loopback only (check with
`ss -ltnp` — nothing should show `0.0.0.0`), API responses are
`Cache-Control: no-store`, and the service worker caches only static
assets, never `/api` data.

## Lost-phone steps

1. Tailscale admin console → Machines → remove the phone.
2. Place Me → Settings → Security → **Sign out everywhere** (re-enter the
   password; every session everywhere dies, yours included — you will be
   signed back in on the current browser).
3. If the password might be known: change it (same panel). Sync resumes
   from the same laptop database; nothing on the phone holds your data
   beyond what the browser cached, and `/api` is never cached.

## Day to day

- Keep the laptop plugged in and disable sleep while you want phone access.
- After an update changes the frontend port, re-press **Publish** in
  Settings → Phone access — the card shows the port it will publish and
  whether Serve still points at it.
- Full-disk encryption on the laptop is assumed (SQLite and uploads are
  plaintext at rest). Encrypt backups (`place-me backup` output) before
  copying them anywhere.
- Production builds only for the tailnet-facing instance
  (`next build && next start`, which is what `run.sh` does) — never
  `next dev`.

## Troubleshooting

| Symptom | Likely cause |
|---|---|
| Phone can't load the URL | Tailscale VPN off on the phone; or Serve not running (Settings → Phone access (or `tailscale serve status`)) |
| "Your laptop isn't answering" page | Laptop asleep, Place Me stopped, or the frontend port changed after an update |
| Login loop / 403 on writes | `PLACE_ME_PUBLIC_ORIGIN` doesn't exactly match the URL you opened (scheme + host, no path) |
| Cookie "forgot" you | 45 minutes idle, or 12h absolute session cap — log in again |
| Locked out after typos | 5 wrong passwords → temporary lockout (60s doubling) — wait, then type carefully |
