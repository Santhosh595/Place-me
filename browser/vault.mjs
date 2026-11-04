import crypto from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { execFileSync } from "node:child_process";

const SERVICE = "career-os-browser";

const PYTHON_KEY = `
import base64
import os
import sys
import keyring

service, user = sys.argv[1], sys.argv[2]
value = keyring.get_password(service, user)
if not value:
    value = base64.b64encode(os.urandom(32)).decode("ascii")
    keyring.set_password(service, user, value)
print(value)
`;

function homeDataDir() {
  const base = process.env.XDG_DATA_HOME || path.join(os.homedir(), ".local", "share");
  return path.join(base, "career-os");
}

function chmodPrivate(file, mode = 0o600) {
  try {
    fs.chmodSync(file, mode);
  } catch {
    /* best effort on platforms without POSIX modes */
  }
}

export class Vault {
  constructor(dataDir = process.env.CAREER_OS_DATA_DIR || homeDataDir()) {
    this.dataDir = path.resolve(dataDir);
    this.browserDir = path.join(this.dataDir, "browser");
    this.sessionsDir = path.join(this.browserDir, "sessions");
    this.keyFile = path.join(this.browserDir, "vault.key");
    this.key = null;
    this.keySource = "unavailable";
    fs.mkdirSync(this.sessionsDir, { recursive: true, mode: 0o700 });
    chmodPrivate(this.browserDir, 0o700);
    chmodPrivate(this.sessionsDir, 0o700);
  }

  loadKey() {
    if (this.key) return this.key;
    const user = `${process.getuid?.() ?? "user"}:vault`;
    try {
      const out = execFileSync(
        process.env.CAREER_OS_PYTHON || "python3",
        ["-c", PYTHON_KEY, SERVICE, user],
        { encoding: "utf8", timeout: 15000, stdio: ["ignore", "pipe", "ignore"] },
      ).trim();
      const key = Buffer.from(out, "base64");
      if (key.length !== 32) throw new Error("bad key length");
      this.key = key;
      this.keySource = "os-keyring";
      return this.key;
    } catch {
      this.key = this.fileKey();
      this.keySource = "key-file-0600";
      return this.key;
    }
  }

  fileKey() {
    try {
      const existing = fs.readFileSync(this.keyFile);
      if (existing.length === 32) {
        chmodPrivate(this.keyFile);
        return existing;
      }
    } catch {
      /* create below */
    }
    const key = crypto.randomBytes(32);
    const tmp = `${this.keyFile}.${process.pid}.tmp`;
    fs.writeFileSync(tmp, key, { mode: 0o600 });
    fs.renameSync(tmp, this.keyFile);
    chmodPrivate(this.keyFile);
    return key;
  }

  sessionPath(site) {
    if (!/^[a-z0-9-]+$/.test(site)) throw new Error("invalid site");
    return path.join(this.sessionsDir, `${site}.json`);
  }

  metaPath(site) {
    if (!/^[a-z0-9-]+$/.test(site)) throw new Error("invalid site");
    return path.join(this.sessionsDir, `${site}.meta.json`);
  }

  encrypt(value) {
    const key = this.loadKey();
    const iv = crypto.randomBytes(12);
    const cipher = crypto.createCipheriv("aes-256-gcm", key, iv);
    const data = Buffer.concat([cipher.update(JSON.stringify(value), "utf8"), cipher.final()]);
    return JSON.stringify({
      version: 1,
      alg: "aes-256-gcm",
      iv: iv.toString("base64"),
      tag: cipher.getAuthTag().toString("base64"),
      data: data.toString("base64"),
    });
  }

  decrypt(text) {
    const key = this.loadKey();
    const box = JSON.parse(text);
    if (box.version !== 1 || box.alg !== "aes-256-gcm") throw new Error("unsupported vault format");
    const decipher = crypto.createDecipheriv("aes-256-gcm", key, Buffer.from(box.iv, "base64"));
    decipher.setAuthTag(Buffer.from(box.tag, "base64"));
    return JSON.parse(
      Buffer.concat([
        decipher.update(Buffer.from(box.data, "base64")),
        decipher.final(),
      ]).toString("utf8"),
    );
  }

  save(site, state, origin) {
    const file = this.sessionPath(site);
    const tmp = `${file}.${process.pid}.tmp`;
    fs.writeFileSync(tmp, this.encrypt(state), { mode: 0o600 });
    fs.renameSync(tmp, file);
    chmodPrivate(file);
    const meta = { site, origin, savedAt: new Date().toISOString() };
    const metaFile = this.metaPath(site);
    const metaTmp = `${metaFile}.${process.pid}.tmp`;
    fs.writeFileSync(metaTmp, JSON.stringify(meta), { mode: 0o600 });
    fs.renameSync(metaTmp, metaFile);
    chmodPrivate(metaFile);
    return meta;
  }

  load(site) {
    return this.decrypt(fs.readFileSync(this.sessionPath(site), "utf8"));
  }

  meta(site) {
    try {
      return JSON.parse(fs.readFileSync(this.metaPath(site), "utf8"));
    } catch {
      return null;
    }
  }

  remove(site) {
    for (const file of [this.sessionPath(site), this.metaPath(site)]) {
      try {
        fs.unlinkSync(file);
      } catch {
        /* already gone */
      }
    }
  }

  status() {
    const connected = [];
    let files = [];
    try {
      files = fs.readdirSync(this.sessionsDir);
    } catch {
      files = [];
    }
    for (const file of files) {
      if (!file.endsWith(".meta.json")) continue;
      try {
        const meta = JSON.parse(fs.readFileSync(path.join(this.sessionsDir, file), "utf8"));
        if (meta.site && fs.existsSync(this.sessionPath(meta.site))) {
          connected.push({ site: meta.site, origin: meta.origin, savedAt: meta.savedAt });
        }
      } catch {
        /* a damaged meta file is not a connection */
      }
    }
    return { connected, keySource: this.keySource };
  }
}
