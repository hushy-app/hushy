// A stand-in engine for looking at the window and the tray popup in a browser,
// with `npm run dev`. Only in development, and only outside the app: the real
// app talks to the real engine, and builds leave this out.
//
// The address picks the case to show, as in `/?scene=muted&theme=light`:
// scene = running (default), muted, bypass, noise-off, no-cable, disconnected,
// clipping, setup, clip, problems; theme = dark, light, system; contrast=more;
// motion=reduce.
import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";

if (import.meta.env.DEV && !("__TAURI_INTERNALS__" in window)) start();

function start() {
  const query = new URLSearchParams(location.search);
  const scene = query.get("scene") ?? "running";
  const device = (id: string, name: string) => ({ id, name });
  const usb = device("usb", "USB Microphone");
  const cable = device("cable", "CABLE Input (VB-Audio Virtual Cable)");
  const band = (kind: string, frequency: number, gain_db = 0, q = 0.71) => ({ kind, frequency, gain_db, q });
  const eq = [
    band("low_shelf", 100),
    band("peak", 250, 0, 1),
    band("peak", 1000, 0, 1),
    band("peak", 6000, -7),
    band("high_shelf", 8000),
  ];
  /** What a reset puts each band back to: flat, where the engine starts it. */
  const flat = [band("low_shelf", 100), band("peak", 250, 0, 1), band("peak", 1000, 0, 1), band("peak", 4000, 0, 1), band("high_shelf", 8000)];
  const state: Record<string, any> = {
    inputs: [usb, device("webcam", "Webcam"), device("headset", "Headset (Hands-Free AG Audio)")],
    outputs: [device("speakers", "Speakers"), cable],
    input: usb,
    output: cable,
    status: "running",
    warning: null,
    noise: true,
    strength: 100,
    gain_db: 6,
    gain_on: true,
    eq_on: true,
    eq,
    eq_curve: Array.from({ length: 200 }, (_, i) => -7 * Math.exp(-(((i - 170) / 18) ** 2))),
    tone_eq: [band("low_shelf", 200), band("high_shelf", 4000)],
    rate: 48000,
    tone: 0,
    room: 0,
    tone_curve: Array.from({ length: 200 }, () => 0),
    gate_on: false,
    gate: { threshold_db: -45, attack_ms: 3, hold_ms: 120, release_ms: 150 },
    compressor_on: false,
    compressor: { threshold_db: -18, ratio: 3, attack_ms: 10, release_ms: 120, makeup_db: 3 },
    limiter_on: false,
    limiter: { ceiling_db: -1, release_ms: 50 },
    compare: false,
    mute: false,
    bypass: false,
    cable,
    default_mic: true,
    presets: [
      { id: "1", name: "Calls" },
      { id: "2", name: "Gaming" },
      { id: "3", name: "Recording" },
      { id: "4", name: "My old setup" },
    ],
    preset: "1",
    preset_problem: null,
    clip: null,
    clip_processed: true,
    clip_problem: null,
    tray: "on",
    hotkeys: ["noise", "mute", "next_preset", "bypass"].map((action) => ({
      action,
      keys: `Ctrl+Alt+${{ noise: "N", mute: "M", next_preset: "P", bypass: "B" }[action]}`,
      available: true,
    })),
    recording_hotkey: null,
    hotkey_problem: null,
    hands_free: ["headset"],
    equalizer_apo: false,
    appearance: {
      theme: query.get("theme") ?? "dark",
      high_contrast: query.get("contrast") === "more",
      reduce_motion: query.get("motion") === "reduce",
    },
  };
  const scenes: Record<string, () => void> = {
    muted: () => (state.mute = true),
    bypass: () => (state.bypass = true),
    "noise-off": () => (state.noise = false),
    "no-cable": () => Object.assign(state, { cable: null, output: null, status: "idle", default_mic: false }),
    disconnected: () => Object.assign(state, { status: "failed", inputs: state.inputs.slice(1) }),
    clipping: () => (state.warning = "Your microphone is too loud. Lower its level in your sound settings"),
    setup: () => Object.assign(state, { input: null, status: "idle", equalizer_apo: true }),
    clip: () =>
      (state.clip = {
        recording: false,
        playing: true,
        seconds: 12.4,
        limit_seconds: 30,
        position: 5.1,
        peaks: Array.from({ length: 100 }, (_, i) => Math.abs(Math.sin(i / 4)) * 0.8),
      }),
    problems: () =>
      Object.assign(state, {
        hotkey_problem: "! Ctrl+Alt+B is used by another app. Choose different keys.",
        preset_problem: "Could not read the preset file",
        clip_problem: "No speakers or headphones found",
        presets: [{ id: "1", name: "Calls" }],
      }),
  };
  scenes[scene]?.();
  const tray = () => {
    if (state.status !== "running" || !state.cable) return "error";
    return state.mute ? "muted" : state.bypass ? "bypass" : "on";
  };

  function send({ type, value }: { type: string; value?: any }) {
    const flags: Record<string, string> = {
      set_noise: "noise",
      set_mute: "mute",
      set_bypass: "bypass",
      set_gain_on: "gain_on",
      set_eq_on: "eq_on",
      set_gate_on: "gate_on",
      set_compressor_on: "compressor_on",
      set_limiter_on: "limiter_on",
      set_compare: "compare",
      set_gain: "gain_db",
      set_strength: "strength",
      set_tone: "tone",
      set_room: "room",
      select_preset: "preset",
      set_clip_processed: "clip_processed",
      record_hotkey: "recording_hotkey",
    };
    const look: Record<string, string> = {
      set_theme: "theme",
      set_high_contrast: "high_contrast",
      set_reduce_motion: "reduce_motion",
    };
    if (type in flags) state[flags[type]] = value;
    else if (type in look) state.appearance = { ...state.appearance, [look[type]]: value };
    else if (type === "select_input") state.input = state.inputs.find((d: { id: string }) => d.id === value) ?? null;
    else if (type === "select_output") state.output = state.outputs.find((d: { id: string }) => d.id === value) ?? null;
    else if (type === "set_band") state.eq[value.index] = value.band;
    else if (type === "reset_band") state.eq[value] = { ...flat[value] };
    else if (type === "set_hotkey") {
      state.recording_hotkey = null;
      state.hotkeys = state.hotkeys.map((h: { action: string }) => (h.action === value.action ? { ...h, keys: value.keys } : h));
    } else if (type === "create_preset" || type === "duplicate_preset") {
      // Roughly as the engine: a copy after its row; New preset puts the copy in use.
      const from = type === "create_preset" ? state.preset : value;
      const at = state.presets.findIndex((p: { id: string }) => p.id === from);
      const copy = { id: `dev-${Date.now()}`, name: `${state.presets[at].name} copy` };
      state.presets = [...state.presets.slice(0, at + 1), copy, ...state.presets.slice(at + 1)];
      if (type === "create_preset") state.preset = copy.id;
    } else if (type === "delete_preset" && state.presets.length > 1) {
      state.presets = state.presets.filter((p: { id: string }) => p.id !== value);
      if (state.preset === value) state.preset = state.presets[0].id;
    } else if (type === "next_preset") {
      const at = state.presets.findIndex((p: { id: string }) => p.id === state.preset);
      state.preset = state.presets[(at + 1) % state.presets.length].id;
    }
    if (state.input && state.output && state.status === "idle" && state.cable) state.status = "running";
  }

  const level = () => -30 + 20 * Math.sin(performance.now() / 300);
  const reading = () => ({ db: level(), clipped: false });
  mockWindows(location.pathname.includes("tray") ? "tray" : "main");
  mockIPC(
    (command, args) => {
      const payload = args as Record<string, any> | undefined;
      switch (command) {
        case "send":
          send(payload!.command);
          return { ...state, tray: tray() };
        case "state":
        case "import_preset":
        case "export_preset":
          return { ...state, tray: tray() };
        case "meters":
          return {
            input: reading(),
            output: reading(),
            gained: reading(),
            gate: reading(),
            removed_db: 12,
            compressed_db: 0,
            limited_db: 0,
            latency_ms: 21,
          };
        case "input_levels":
          return state.inputs.map((d: { id: string }, i: number) => ({ id: d.id, rate: 48000, meter: { db: level() - i * 12, clipped: false } }));
        case "open_cable_download":
          // The stand-in has the user install the cable after a moment, so Setup's success can be seen.
          return new Promise((done) =>
            setTimeout(() => {
              state.cable = cable;
              done(null);
            }, 1500),
          );
        case "plugin:app|version":
          return "0.2.0";
        case "open_licenses":
        case "open_project_page":
          return null;
        case "start_with_computer":
        case "set_start_with_computer":
          return payload?.on ?? false;
        default:
          return null;
      }
    },
    { shouldMockEvents: true },
  );
}
