/** A token bucket: `burst` uses at once, then one more every `every` milliseconds. */
export function limiter(burst: number, every: number, now: () => number = () => performance.now()) {
  let tokens = burst;
  let last = now();
  return () => {
    const t = now();
    tokens = Math.min(burst, tokens + (t - last) / every);
    last = t;
    if (tokens < 1) return false;
    tokens -= 1;
    return true;
  };
}

/**
 * Limits how fast each button can be pressed and each download started. A person never reaches the limits;
 * a stuck key or a script that clicks in a loop does, and the extra clicks are dropped before any component
 * sees them. This protects the visitor's browser. The server has limits of its own (worker/limits.js).
 */
export function limitClicks() {
  const limits = new WeakMap<Element, () => boolean>();
  window.addEventListener(
    "click",
    (event) => {
      const target = event.target instanceof Element ? event.target.closest("button, a[data-download]") : null;
      if (!target) return;
      let allowed = limits.get(target);
      if (!allowed) limits.set(target, (allowed = target.matches("a") ? limiter(2, 3000) : limiter(10, 150)));
      if (allowed()) return;
      event.preventDefault();
      event.stopImmediatePropagation();
    },
    { capture: true },
  );
}
