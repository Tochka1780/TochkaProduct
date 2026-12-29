const http = require("node:http");
const fs = require("node:fs");
const path = require("node:path");
const crypto = require("node:crypto");

const PORT = Number(process.env.PORT || 8080);
const ROOT = __dirname;
const DATA_DIR = process.env.DATA_DIR || (fs.existsSync("/data") ? "/data" : path.join(ROOT, "data"));
const STATS_FILE = path.join(DATA_DIR, "stats.json");
const ADMIN_TOKEN = process.env.ADMIN_TOKEN || "tochka-admin-change-me";
const SALT = process.env.IP_HASH_SALT || "tochka-product-v1";

const MIME = {
  ".html": "text/html; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".js": "application/javascript; charset=utf-8",
  ".json": "application/json; charset=utf-8",
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".jpg": "image/jpeg",
  ".ico": "image/x-icon",
  ".exe": "application/octet-stream",
};

fs.mkdirSync(DATA_DIR, { recursive: true });

function defaultStats() {
  return {
    total_downloads: 0,
    unique_hashes: [],
    by_day: {},
    recent: [],
  };
}

function loadStats() {
  try {
    const raw = fs.readFileSync(STATS_FILE, "utf8");
    const parsed = JSON.parse(raw);
    return {
      total_downloads: Number(parsed.total_downloads || 0),
      unique_hashes: Array.isArray(parsed.unique_hashes) ? parsed.unique_hashes : [],
      by_day: parsed.by_day && typeof parsed.by_day === "object" ? parsed.by_day : {},
      recent: Array.isArray(parsed.recent) ? parsed.recent : [],
    };
  } catch {
    return defaultStats();
  }
}

let stats = loadStats();
let saveTimer = null;

function scheduleSave() {
  if (saveTimer) return;
  saveTimer = setTimeout(() => {
    saveTimer = null;
    try {
      const tmp = `${STATS_FILE}.tmp`;
      fs.writeFileSync(tmp, JSON.stringify(stats, null, 2), "utf8");
      fs.renameSync(tmp, STATS_FILE);
    } catch (e) {
      console.error("Failed to save stats:", e);
    }
  }, 200);
}

function getClientIp(req) {
  const fwd = req.headers["x-forwarded-for"];
  if (typeof fwd === "string" && fwd.trim()) {
    return fwd.split(",")[0].trim();
  }
  return req.socket?.remoteAddress || "unknown";
}

function hashIp(ip) {
  return crypto.createHash("sha256").update(`${SALT}:${ip}`).digest("hex").slice(0, 12);
}

function shortUa(ua) {
  if (!ua || typeof ua !== "string") return "Неизвестно";
  let os = "Другая ОС";
  if (/Windows NT 10/i.test(ua)) os = "Windows 10/11";
  else if (/Windows/i.test(ua)) os = "Windows";
  else if (/Android/i.test(ua)) os = "Android";
  else if (/iPhone|iPad/i.test(ua)) os = "iOS";
  else if (/Mac OS X/i.test(ua)) os = "macOS";
  else if (/Linux/i.test(ua)) os = "Linux";

  let browser = "Браузер";
  if (/Edg\//i.test(ua)) browser = "Edge";
  else if (/YaBrowser/i.test(ua)) browser = "Yandex";
  else if (/OPR\//i.test(ua)) browser = "Opera";
  else if (/Chrome\//i.test(ua)) browser = "Chrome";
  else if (/Firefox\//i.test(ua)) browser = "Firefox";
  else if (/Safari\//i.test(ua)) browser = "Safari";
  else if (/curl/i.test(ua)) browser = "curl";

  return `${os} · ${browser}`;
}

function recordDownload(req, filename) {
  const ipHash = hashIp(getClientIp(req));
  const now = new Date();
  const day = now.toISOString().slice(0, 10);

  stats.total_downloads += 1;
  if (!stats.unique_hashes.includes(ipHash)) {
    stats.unique_hashes.push(ipHash);
  }
  stats.by_day[day] = (stats.by_day[day] || 0) + 1;
  stats.recent.unshift({
    at: now.toISOString(),
    client: ipHash,
    ua: shortUa(req.headers["user-agent"]),
    file: filename,
  });
  if (stats.recent.length > 50) {
    stats.recent.length = 50;
  }
  scheduleSave();
}

function parseAuth(req) {
  const hdr = req.headers["authorization"];
  if (typeof hdr === "string" && hdr.startsWith("Bearer ")) {
    return hdr.slice(7).trim();
  }
  const url = new URL(req.url, `http://localhost:${PORT}`);
  const q = url.searchParams.get("token");
  if (q) return q.trim();
  return "";
}

function sendJson(res, status, data) {
  const body = JSON.stringify(data);
  res.writeHead(status, {
    "Content-Type": "application/json; charset=utf-8",
    "Cache-Control": "no-store",
    "Content-Length": Buffer.byteLength(body),
  });
  res.end(body);
}

function safeResolve(urlPath) {
  const clean = decodeURIComponent(urlPath.split("?")[0]);
  const full = path.normalize(path.join(ROOT, clean));
  if (!full.startsWith(ROOT)) return null;
  return full;
}

const VERSION_FILE = path.join(ROOT, "version.json");
const SETUP_FILE = path.join(ROOT, "downloads", "TochkaProduct-Skia-Setup.exe");

function getVersionInfo() {
  let meta = {
    version: "0.1.0",
    build_id: "dev",
    download_url: "/downloads/TochkaProduct-Skia-Setup.exe",
    notes: "Обновление TochkaProduct (Skia)",
  };
  try {
    const raw = fs.readFileSync(VERSION_FILE, "utf8").replace(/^\uFEFF/, "");
    const parsed = JSON.parse(raw);
    meta = { ...meta, ...parsed };
  } catch {}
  try {
    meta.size = fs.statSync(SETUP_FILE).size;
  } catch {
    meta.size = meta.size || 0;
  }
  return meta;
}

const server = http.createServer((req, res) => {
  const url = new URL(req.url || "/", `http://localhost:${PORT}`);
  const pathname = url.pathname;

  // Healthcheck
  if (pathname === "/healthz") {
    return sendJson(res, 200, { ok: true });
  }

  // Public auto-updater version endpoint
  if (pathname === "/api/version") {
    return sendJson(res, 200, getVersionInfo());
  }

  // Admin panel page
  if (pathname === "/admin" || pathname === "/admin/") {
    const adminPath = path.join(ROOT, "admin.html");
    fs.readFile(adminPath, (err, data) => {
      if (err) {
        res.writeHead(404);
        return res.end("Not found");
      }
      res.writeHead(200, { "Content-Type": "text/html; charset=utf-8", "Cache-Control": "no-store" });
      res.end(data);
    });
    return;
  }

  // Admin stats API (protected)
  if (pathname === "/api/admin/stats") {
    const token = parseAuth(req);
    if (!token || token !== ADMIN_TOKEN) {
      return sendJson(res, 401, { error: "Неверный токен доступа" });
    }
    const today = new Date().toISOString().slice(0, 10);
    return sendJson(res, 200, {
      total_downloads: stats.total_downloads,
      unique_downloads: stats.unique_hashes.length,
      today_downloads: stats.by_day[today] || 0,
      by_day: stats.by_day,
      recent: stats.recent,
    });
  }

  // Admin reset endpoint (optional)
  if (pathname === "/api/admin/reset" && req.method === "POST") {
    const token = parseAuth(req);
    if (!token || token !== ADMIN_TOKEN) {
      return sendJson(res, 401, { error: "Неверный токен доступа" });
    }
    stats = defaultStats();
    scheduleSave();
    return sendJson(res, 200, { ok: true });
  }

  // Tracked downloads
  if (pathname.startsWith("/downloads/")) {
    const filePath = safeResolve(pathname);
    if (!filePath || !fs.existsSync(filePath) || fs.statSync(filePath).isDirectory()) {
      res.writeHead(404);
      return res.end("File not found");
    }
    const stat = fs.statSync(filePath);
    const filename = path.basename(filePath);
    // Only count GET requests (avoid double counting HEAD / preflight)
    if (req.method === "GET") {
      recordDownload(req, filename);
    }
    res.writeHead(200, {
      "Content-Type": "application/octet-stream",
      "Content-Disposition": `attachment; filename="${filename}"`,
      "Content-Length": stat.size,
      "Cache-Control": "no-cache",
    });
    if (req.method === "HEAD") {
      return res.end();
    }
    fs.createReadStream(filePath).pipe(res);
    return;
  }

  // Static files (block direct access to server.js / Dockerfile / data/)
  if (
    pathname === "/server.js" ||
    pathname === "/Dockerfile" ||
    pathname.startsWith("/data/") ||
    pathname.startsWith("/.")
  ) {
    res.writeHead(404);
    return res.end("Not found");
  }

  let filePath = safeResolve(pathname === "/" ? "/index.html" : pathname);
  if (!filePath || !fs.existsSync(filePath) || fs.statSync(filePath).isDirectory()) {
    filePath = path.join(ROOT, "index.html");
  }

  const ext = path.extname(filePath).toLowerCase();
  const contentType = MIME[ext] || "application/octet-stream";
  fs.readFile(filePath, (err, data) => {
    if (err) {
      res.writeHead(404);
      return res.end("Not found");
    }
    res.writeHead(200, { "Content-Type": contentType });
    res.end(data);
  });
});

server.listen(PORT, "0.0.0.0", () => {
  console.log(`TochkaProduct site listening on port ${PORT} (data dir: ${DATA_DIR})`);
});
