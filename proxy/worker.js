const UPSTREAM = "https://scanner-production-b45a9539.up.railway.app";

const ALLOWED_PATHS = new Set([
  "/",
  "/health",
  "/api/lots",
  "/api/emission",
  "/api/clans",
  "/api/snapshot",
]);

const CORS_HEADERS = {
  "Access-Control-Allow-Origin": "*",
  "Access-Control-Allow-Methods": "GET, HEAD, OPTIONS",
  "Access-Control-Allow-Headers": "Content-Type, User-Agent",
};

export default {
  async fetch(request) {
    if (request.method === "OPTIONS") {
      return new Response(null, { status: 204, headers: CORS_HEADERS });
    }

    if (request.method !== "GET" && request.method !== "HEAD") {
      return new Response(JSON.stringify({ error: "method not allowed" }), {
        status: 405,
        headers: {
          "Content-Type": "application/json; charset=utf-8",
          ...CORS_HEADERS,
        },
      });
    }

    const incomingUrl = new URL(request.url);
    if (!ALLOWED_PATHS.has(incomingUrl.pathname)) {
      return new Response(JSON.stringify({ error: "not found" }), {
        status: 404,
        headers: {
          "Content-Type": "application/json; charset=utf-8",
          ...CORS_HEADERS,
        },
      });
    }

    const targetUrl = `${UPSTREAM}${incomingUrl.pathname}${incomingUrl.search}`;
    const upstreamResp = await fetch(targetUrl, {
      method: request.method,
      headers: {
        "User-Agent": request.headers.get("User-Agent") || "TochkaProduct-Proxy/0.1",
      },
      cf: {
        // Slightly cache hot GET snapshots at the edge to reduce upstream load
        cacheTtl: incomingUrl.pathname === "/api/lots" ? 3 : 0,
        cacheEverything: incomingUrl.pathname === "/api/lots",
      },
    });

    const headers = new Headers(upstreamResp.headers);
    for (const [k, v] of Object.entries(CORS_HEADERS)) {
      headers.set(k, v);
    }

    return new Response(upstreamResp.body, {
      status: upstreamResp.status,
      statusText: upstreamResp.statusText,
      headers,
    });
  },
};
