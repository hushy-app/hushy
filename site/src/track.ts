/** The home page is a row of panels. On a wide screen, scrolling down slides the row sideways. */
export interface Rail {
  /** True while the panels slide sideways. */
  readonly horizontal: boolean;
  /** The panel in view, from 0. */
  readonly index: number;
  /** Calls `fn` when the panel in view changes. */
  onChange(fn: (index: number) => void): void;
  /** Scrolls to a panel. */
  go(index: number): void;
}

const NAV = 72;
/** Wider than the old 1440, so the first panel has room for a large window beside its text. */
const DRAWN_WIDTH = 1680;
/** The canvas is 828 high; the rest is air between it and the nav bar and the footer. */
const DRAWN_HEIGHT = 828 + 2 * 76;
const reduced = () => document.documentElement.dataset.motion === "reduce";

export function track(): Rail {
  const root = document.documentElement;
  const el = document.querySelector<HTMLElement>("#track");
  const panels = [...document.querySelectorAll<HTMLElement>(".panel")];
  const links = [...document.querySelectorAll<HTMLAnchorElement>("[data-panel-link]")];
  const wide = matchMedia("(min-width: 768px) and (prefers-reduced-motion: no-preference)");
  const listeners: ((index: number) => void)[] = [];
  let index = 0;

  const horizontal = () => !!el && wide.matches && !reduced();
  const span = () => (el ? el.offsetHeight - innerHeight : 0);
  const top = () => (el ? el.getBoundingClientRect().top + scrollY : 0);

  function current() {
    if (horizontal()) {
      const p = Math.min(1, Math.max(0, (scrollY - top()) / Math.max(1, span())));
      root.style.setProperty("--p", p.toFixed(5));
      return Math.round(p * (panels.length - 1));
    }
    root.style.setProperty("--p", "0");
    let found = 0;
    for (const [i, panel] of panels.entries()) if (panel.getBoundingClientRect().top <= innerHeight / 3) found = i;
    return found;
  }

  function update() {
    root.style.setProperty("--panels", String(panels.length));
    root.style.setProperty("--s", Math.min(1.6, innerWidth / DRAWN_WIDTH, (innerHeight - NAV) / DRAWN_HEIGHT).toFixed(4));
    const next = panels.length ? current() : 0;
    if (next === index) return;
    index = next;
    for (const link of links) link.setAttribute("aria-current", String(Number(link.dataset.panelLink) + 1 === index));
    for (const fn of listeners) fn(index);
  }

  // ---- Eased scrolling -------------------------------------------------------
  // On a wide screen, the wheel moves a target and the page follows it a part of the way each frame.
  // Keys, the scrollbar and touch stay as the browser makes them.
  const EASE = 0.12;
  let target = scrollY;
  let raf = 0;
  let idle = 0;
  const maxScroll = () => document.documentElement.scrollHeight - innerHeight;

  function follow() {
    const gap = target - scrollY;
    if (Math.abs(gap) < 0.5) {
      scrollTo({ top: target, behavior: "instant" });
      raf = 0;
      return;
    }
    scrollTo({ top: scrollY + gap * EASE, behavior: "instant" });
    raf = requestAnimationFrame(follow);
  }
  function glideTo(y: number) {
    target = Math.min(maxScroll(), Math.max(0, y));
    if (!raf) raf = requestAnimationFrame(follow);
  }
  /** After the wheel rests, a panel that is almost in place settles into place. */
  function settle() {
    const spacing = span() / (panels.length - 1);
    const nearest = Math.round((target - top()) / spacing);
    const place = top() + nearest * spacing;
    if (nearest >= 0 && nearest < panels.length && Math.abs(target - place) <= spacing * 0.12) glideTo(place);
  }
  addEventListener(
    "wheel",
    (event) => {
      if (!horizontal() || event.ctrlKey || event.deltaY === 0 || Math.abs(event.deltaX) > Math.abs(event.deltaY)) return;
      // A long message scrolls in its own box, until its end.
      const box = event.target instanceof HTMLTextAreaElement ? event.target : null;
      if (box && (event.deltaY < 0 ? box.scrollTop > 0 : box.scrollTop + box.clientHeight < box.scrollHeight - 1)) return;
      event.preventDefault();
      if (!raf) target = scrollY;
      glideTo(target + event.deltaY * (event.deltaMode === 1 ? 32 : 1));
      window.clearTimeout(idle);
      idle = window.setTimeout(settle, 160);
    },
    { passive: false },
  );

  function go(to: number, smooth = true) {
    const i = Math.min(panels.length - 1, Math.max(0, to));
    if (horizontal()) {
      const y = top() + (i / (panels.length - 1)) * span();
      if (smooth && !reduced()) glideTo(y);
      else {
        scrollTo({ top: y, behavior: "instant" });
        target = y;
      }
    } else {
      panels[i]?.scrollIntoView({ behavior: smooth && !reduced() ? "smooth" : "instant" });
    }
  }

  let queued = false;
  const queue = () => {
    if (!raf) target = scrollY;
    if (queued) return;
    queued = true;
    requestAnimationFrame(() => {
      queued = false;
      update();
    });
  };
  addEventListener("scroll", queue, { passive: true });
  addEventListener("resize", queue);
  wide.addEventListener("change", queue);

  for (const link of links) {
    link.addEventListener("click", (event) => {
      if (!el) return; // another page: the link goes to the home page
      event.preventDefault();
      const to = Number(link.dataset.panelLink) + 1;
      history.replaceState(null, "", link.getAttribute("href")!.replace("./", ""));
      go(to);
    });
  }

  // The wordmark goes to the first panel in place. A plain link to this same address reloads the page
  // with the browser's old scroll position, which leaves the panels half drawn.
  document.querySelector<HTMLAnchorElement>(".brand")?.addEventListener("click", (event) => {
    if (!el || event.metaKey || event.ctrlKey || event.shiftKey) return;
    event.preventDefault();
    history.replaceState(null, "", location.pathname);
    go(0);
  });
  history.scrollRestoration = "manual";

  update();
  // A link such as /#try from another page.
  const hash = location.hash.slice(1);
  const hashTarget = panels.findIndex((panel) => panel.id === hash);
  if (hashTarget > 0) {
    const jump = () => go(hashTarget, false);
    requestAnimationFrame(jump);
    // The browser's own scroll to the address' target can land after this; the panel is what counts.
    addEventListener("load", () => setTimeout(jump, 60), { once: true });
  }

  // Arrow keys and Page keys already scroll. Home and End are fine as they are.
  return {
    get horizontal() {
      return horizontal();
    },
    get index() {
      return index;
    },
    onChange: (fn) => listeners.push(fn),
    go,
  };
}
