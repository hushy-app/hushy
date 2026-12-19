// Forwards the website's feedback form as an email, through Resend. Nothing of the feedback is stored here:
// only how many were sent today. The address for the rate limit is held in memory.
import { Buffer } from "node:buffer";
import { DurableObject } from "cloudflare:workers";
import { Limits } from "./limits.js";

// The form (site/src/feedback.ts) has the same limits.
const KINDS = { bug: "Bug", suggestion: "Suggestion", question: "Question", other: "Other" };
const MOST_TEXT = 5000;
const MOST_FILES = 5;
const MOST_FILE_BYTES = 10 * 1024 * 1024;
const TYPES = /\.(png|jpe?g|gif|webp|heic|mp4|mov|webm|wav|mp3|m4a|txt|log|json|pdf|zip)$/i;
const EMAIL = /^[^\s@<>()[\]\\,;:"]{1,64}@[a-z0-9-]+(\.[a-z0-9-]+)+$/i;

/** The whole request: the files, the text and what the form adds around them. */
export const MOST_BYTES = MOST_FILE_BYTES + 64 * 1024;
/** Each address can send 3 at once, then one more every minute. */
const BURST = 3;
const PER_SECOND = 1 / 60;
/** For all visitors together, so a flood cannot fill the mailbox or use up Resend's 100 a day. */
const MOST_A_DAY = 60;
/** Large requests held at one time: an object has 128 MB of memory. */
const MOST_OPEN = 3;

const refuse = (status, error) => Response.json({ error }, { status });

export class Feedback extends DurableObject {
  limits = new Limits(BURST, PER_SECOND);
  open = 0;

  async fetch(request) {
    if (!this.env.RESEND_API_KEY || !this.env.FEEDBACK_TO) return refuse(503, "not set up");
    if (this.open >= MOST_OPEN) return refuse(503, "busy");
    this.open += 1;
    try {
      return await this.forward(request);
    } finally {
      this.open -= 1;
    }
  }

  async forward(request) {
    let form;
    try {
      form = await request.formData();
    } catch {
      return refuse(400, "bad request");
    }
    const text = (name) => (typeof form.get(name) === "string" ? form.get(name).trim() : "");
    const kind = Object.hasOwn(KINDS, text("kind")) ? KINDS[text("kind")] : null;
    const message = text("message");
    const email = text("email");
    const files = form.getAll("files").filter((file) => typeof file !== "string" && file.size > 0);
    // The browser counts a line break as one character, and the form sends it as two.
    if (!kind || !message || message.replace(/\r\n/g, "\n").length > MOST_TEXT) return refuse(400, "bad request");
    if (email && (email.length > 254 || !EMAIL.test(email))) return refuse(400, "bad email");
    if (files.length > MOST_FILES || files.some((file) => !TYPES.test(file.name))) return refuse(400, "bad files");
    if (files.reduce((sum, file) => sum + file.size, 0) > MOST_FILE_BYTES) return refuse(413, "too large");

    if (!this.limits.allow(request.headers.get("X-Address") ?? "")) return refuse(429, "too many");
    if (!(await this.today())) return refuse(429, "too many");

    const attachments = [];
    for (const file of files) {
      attachments.push({
        filename: file.name.replace(/[\u0000-\u001f\u007f"\\/:*?<>|]/g, "_").slice(-100),
        content: Buffer.from(await file.arrayBuffer()).toString("base64"),
      });
    }
    const start = message.replace(/\s+/g, " ");
    try {
      const response = await fetch("https://api.resend.com/emails", {
        method: "POST",
        headers: { Authorization: `Bearer ${this.env.RESEND_API_KEY}`, "Content-Type": "application/json" },
        body: JSON.stringify({
          from: this.env.FEEDBACK_FROM,
          to: [this.env.FEEDBACK_TO],
          subject: `[Hushy] ${kind}: ${start.length > 60 ? `${start.slice(0, 60)}…` : start}`,
          // Plain text, so nothing a visitor writes can become a link or a picture in disguise.
          text: `${message}\n\n-- \nKind: ${kind}\nFrom: ${email || "no email given"}\nFiles: ${attachments.length || "none"}\nSent with the form on the Hushy website. The email address is not verified.`,
          ...(email ? { reply_to: email } : {}),
          ...(attachments.length ? { attachments } : {}),
        }),
        signal: AbortSignal.timeout(30_000),
      });
      if (response.ok) return Response.json({ sent: true });
      console.error("Resend refused the email:", response.status, await response.text());
    } catch (error) {
      console.error("Resend did not answer:", error);
    }
    return refuse(502, "not sent");
  }

  /** Counts one more email for today. False when today is full. */
  async today() {
    const day = new Date().toISOString().slice(0, 10);
    const saved = await this.ctx.storage.get("sent");
    const n = saved?.day === day ? saved.n : 0;
    if (n >= MOST_A_DAY) return false;
    await this.ctx.storage.put("sent", { day, n: n + 1 });
    return true;
  }
}
