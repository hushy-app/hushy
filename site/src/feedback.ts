import { play } from "../../ui/sound";

/** The site's server (worker/) forwards the form as an email. Without one, there is no form on the page. */
const SERVER: string = import.meta.env.VITE_COUNTER_URL ?? "";
/** The server has the same limits (worker/feedback.js). */
const MOST_FILES = 5;
const MOST_FILE_BYTES = 10 * 1024 * 1024;
const TYPES = /\.(png|jpe?g|gif|webp|heic|mp4|mov|webm|wav|mp3|m4a|txt|log|json|pdf|zip)$/i;

const HINTS: Record<string, string> = {
  bug: "What happened? What did you expect?",
  suggestion: "What should Hushy do?",
  question: "What do you want to know?",
  other: "What is on your mind?",
};
const ERRORS: Record<number, string> = {
  413: "The files are too large. Remove one and try again.",
  429: "Too many messages right now. Try again later.",
};

const size = (bytes: number) => (bytes < 1024 * 1024 ? `${Math.max(1, Math.round(bytes / 1024))} KB` : `${(bytes / 1024 / 1024).toFixed(1)} MB`);

export function feedback() {
  const card = document.querySelector<HTMLElement>("#feedback");
  if (!card || !SERVER) return;
  const $ = <T extends HTMLElement>(selector: string) => card.querySelector<T>(selector)!;
  const form = $<HTMLFormElement>("form");
  const message = $<HTMLTextAreaElement>("textarea");
  const email = $<HTMLInputElement>("input[type=email]");
  const composer = $(".composer");
  const picker = $<HTMLInputElement>("input[type=file]");
  const list = $(".files");
  const note = $(".feedback-note");
  const submit = $<HTMLButtonElement>("button[type=submit]");
  const sent = $(".feedback-sent");
  let files: File[] = [];
  let sending = false;
  card.hidden = false;

  const say = (text: string) => (note.textContent = text);

  function draw() {
    list.hidden = !files.length;
    list.replaceChildren(
      ...files.map((file) => {
        const item = document.createElement("li");
        const name = document.createElement("span");
        name.textContent = file.name;
        const detail = document.createElement("small");
        detail.textContent = size(file.size);
        const remove = document.createElement("button");
        remove.type = "button";
        remove.setAttribute("aria-label", `Remove ${file.name}`);
        remove.innerHTML = '<svg viewBox="0 0 16 16" aria-hidden="true"><path d="m4 4 8 8M12 4l-8 8" /></svg>';
        remove.addEventListener("click", () => {
          if (sending) return;
          files = files.filter((other) => other !== file);
          say("");
          draw();
          $(".attach").focus();
        });
        item.append(name, detail, remove);
        return item;
      }),
    );
  }

  /** Takes the files that pass, and says why the others do not. */
  function add(more: Iterable<File>) {
    if (sending) return;
    let problem = "";
    for (const file of more) {
      const total = files.reduce((sum, other) => sum + other.size, file.size);
      if (!TYPES.test(file.name)) problem = `${file.name} is not a type we can take.`;
      else if (!file.size) problem = `${file.name} is empty.`;
      else if (files.length >= MOST_FILES) problem = `You can attach ${MOST_FILES} files.`;
      else if (total > MOST_FILE_BYTES) problem = `${file.name} does not fit. The limit is ${size(MOST_FILE_BYTES)} in total.`;
      else files.push(file);
    }
    say(problem);
    draw();
  }

  $(".attach").addEventListener("click", () => picker.click());
  picker.addEventListener("change", () => {
    add(picker.files ?? []);
    picker.value = ""; // so the same file can be picked again after it is removed
  });
  // A screenshot can be pasted, and files dropped anywhere on the card.
  message.addEventListener("paste", (event) => {
    // Text copied from a document can carry a picture of itself: the text is what was meant.
    if (!event.clipboardData?.files.length || event.clipboardData.types.includes("text/plain")) return;
    event.preventDefault();
    add(event.clipboardData.files);
  });
  const carriesFiles = (event: DragEvent) => !!event.dataTransfer?.types.includes("Files");
  card.addEventListener("dragover", (event) => {
    if (!carriesFiles(event)) return;
    event.preventDefault();
    composer.classList.add("drop");
  });
  card.addEventListener("dragleave", (event) => {
    if (!card.contains(event.relatedTarget as Node | null)) composer.classList.remove("drop");
  });
  card.addEventListener("drop", (event) => {
    composer.classList.remove("drop");
    if (!carriesFiles(event)) return;
    event.preventDefault();
    add(event.dataTransfer!.files);
  });

  form.addEventListener("change", (event) => {
    const input = event.target as HTMLInputElement;
    if (input.name !== "kind") return;
    message.placeholder = HINTS[input.value];
    play("select");
  });

  form.addEventListener("submit", async (event) => {
    event.preventDefault(); // the form checks itself (novalidate), to show its words in the card
    if (sending) return;
    if (!message.value.trim()) {
      say("Write a message first.");
      message.focus();
      return;
    }
    if (!email.validity.valid) {
      say("Check the email address, or leave it empty.");
      email.focus();
      return;
    }
    const body = new FormData(form);
    for (const file of files) body.append("files", file);
    sending = true;
    submit.setAttribute("aria-disabled", "true");
    submit.textContent = "Sending";
    say("");
    let status = 0;
    try {
      const response = await fetch(new URL("/feedback", SERVER), { method: "POST", body, credentials: "omit", signal: AbortSignal.timeout(90_000) });
      status = response.status;
    } catch {
      /* offline or too slow: what was written stays in the form */
    }
    sending = false;
    submit.removeAttribute("aria-disabled");
    submit.textContent = "Send";
    if (status !== 200) {
      say(ERRORS[status] ?? "It was not sent. Try again.");
      return;
    }
    const answer = email.value.trim() !== "";
    form.reset();
    message.placeholder = HINTS.bug;
    files = [];
    draw();
    $(".feedback-answer").textContent = answer ? "We can answer you by email." : "We read every message.";
    card.dataset.sent = "";
    form.inert = true;
    sent.inert = false;
    sent.focus();
    play("on");
  });

  $(".feedback-again").addEventListener("click", () => {
    delete card.dataset.sent;
    form.inert = false;
    sent.inert = true;
    message.focus();
  });
}
