/** Addresses held at one time, so a flood of them cannot fill the memory. */
const MOST_ADDRESSES = 10_000;

/** A token bucket for each address, in memory only: `burst` at once, then `perSecond` more every second. */
export class Limits {
  buckets = new Map();

  constructor(burst, perSecond) {
    this.burst = burst;
    this.perSecond = perSecond;
  }

  allow(address, n = 1) {
    const now = Date.now();
    if (this.buckets.size >= MOST_ADDRESSES && !this.buckets.has(address)) {
      for (const [key, bucket] of this.buckets) if (now - bucket.at > (this.burst / this.perSecond) * 1000) this.buckets.delete(key);
      if (this.buckets.size >= MOST_ADDRESSES) return false;
    }
    const bucket = this.buckets.get(address) ?? { left: this.burst, at: now };
    bucket.left = Math.min(this.burst, bucket.left + ((now - bucket.at) / 1000) * this.perSecond);
    bucket.at = now;
    this.buckets.set(address, bucket);
    if (bucket.left < n) return false;
    bucket.left -= n;
    return true;
  }
}

/** An IPv6 visitor has a whole /64 to pick addresses from, so the limit is on the /64. */
export function network(ip) {
  if (!ip.includes(":")) return ip;
  const [head, tail = ""] = ip.split("::");
  const left = head.split(":").filter(Boolean);
  const right = tail.split(":").filter(Boolean);
  const groups = ip.includes("::") ? [...left, ...Array(Math.max(0, 8 - left.length - right.length)).fill("0"), ...right] : left;
  return groups.slice(0, 4).join(":");
}
