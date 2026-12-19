// The website's server. It keeps the shared counter: one number, the clicks on the microphone mesh by all
// visitors together. It also forwards the feedback form as an email (feedback.js).
//   GET  /          -> {"total": 1234}
//   POST /          with a whole number from 1 to 20 as the body adds it, and answers with the new total.
//   POST /feedback  with the form as multipart/form-data emails it, and answers {"sent": true}.
// Only the number is stored. A visitor's IP address is held in memory for the rate limit, and is gone
// after a few minutes.
import { DurableObject } from "cloudflare:workers";
import { MOST_BYTES } from "./feedback.js";
import { Limits, network } from "./limits.js";

export { Feedback } from "./feedback.js";

const MOST_AT_ONCE = 20;
/** Each address can add 60 at once, then one more every second. */
const BURST = 60;
const PER_SECOND = 1;

export class Counter extends DurableObject {
  limits = new Limits(BURST, PER_SECOND);

  async total() {
    return (await this.ctx.storage.get("total")) ?? 0;
  }

  /** Adds `n` for this address. `null` when the address is over its limit. */
  async add(n, address) {
    if (!this.limits.allow(address, n)) return null;
    const total = (await this.total()) + n;
    await this.ctx.storage.put("total", total);
    return total;
  }
}

export default {
  async fetch(request, env) {
    const origin = request.headers.get("Origin") ?? "";
    if (!env.ALLOWED_ORIGINS.split(",").includes(origin)) return new Response("Forbidden", { status: 403 });
    const answer = (status, body) =>
      Response.json(body, {
        status,
        headers: { "Access-Control-Allow-Origin": origin, Vary: "Origin", "Cache-Control": "no-store", "X-Content-Type-Options": "nosniff" },
      });
    const path = new URL(request.url).pathname;
    const address = network(request.headers.get("CF-Connecting-IP") ?? "");
    if (path === "/feedback") {
      if (request.method !== "POST") return answer(405, { error: "method not allowed" });
      // Refused by its length before it is read.
      const length = Number(request.headers.get("Content-Length") ?? NaN);
      if (!(length <= MOST_BYTES)) return answer(413, { error: "too large" });
      const headers = { "Content-Type": request.headers.get("Content-Type") ?? "", "X-Address": address };
      const feedback = env.FEEDBACK.get(env.FEEDBACK.idFromName("site"));
      const response = await feedback.fetch("https://feedback/", { method: "POST", headers, body: request.body });
      return answer(response.status, await response.json());
    }
    if (path !== "/") return answer(404, { error: "not found" });

    const counter = env.COUNTER.get(env.COUNTER.idFromName("site"));
    if (request.method === "GET") return answer(200, { total: await counter.total() });
    if (request.method !== "POST") return answer(405, { error: "method not allowed" });

    // Refused by its length before it is read.
    if (Number(request.headers.get("Content-Length") ?? 99) > 2) return answer(400, { error: "bad request" });
    const body = await request.text();
    const n = /^\d{1,2}$/.test(body) ? Number(body) : 0;
    if (n < 1 || n > MOST_AT_ONCE) return answer(400, { error: "bad request" });
    const total = await counter.add(n, address);
    return total === null ? answer(429, { error: "too many", total: await counter.total() }) : answer(200, { total });
  },
};
