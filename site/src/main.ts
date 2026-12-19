import "@fontsource-variable/geist";
import "../../ui/tokens.css";
import "./site.css";
import "./appwin.css";
import { setSound, soundOn, play } from "../../ui/sound";
import { counter } from "./counter";
import { limitClicks } from "./limit";
import { theme } from "./theme";
import { track } from "./track";
import { lotties } from "./lotties";
import { how } from "./how";
import { demo } from "./demo";
import { downloads } from "./downloads";
import { feedback } from "./feedback";
import { hero } from "./hero";
import { reveal } from "./reveal";

limitClicks(); // first, so it sees every click before the components do
theme();

const sound = document.querySelector<HTMLButtonElement>("#sound-toggle");
if (sound) {
  const show = () => sound.setAttribute("aria-pressed", String(soundOn()));
  show();
  sound.dataset.sound = "off";
  sound.addEventListener("click", () => {
    setSound(!soundOn());
    show();
    if (soundOn()) play("on");
  });
}

document.querySelector("#theme-toggle")?.setAttribute("data-sound", "off");
// Links are not buttons, so the app's role cues do not reach them. They get the same sounds here.
for (const link of document.querySelectorAll<HTMLElement>("[data-panel-link]")) link.addEventListener("click", () => play("select"));
for (const link of document.querySelectorAll<HTMLElement>("[data-download]")) link.addEventListener("click", () => play("primary"));

const rail = track();
// A soft click when the row of panels moves on to the next one.
rail.onChange(() => rail.horizontal && play("detent", 0.35));
reveal(rail);
void counter();
hero();
lotties();
how(rail);
demo();
downloads();
feedback();
