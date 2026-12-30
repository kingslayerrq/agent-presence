/** Given only to this page, in the part of the address browsers keep to themselves. */
const key = location.hash.slice(1);
const $ = (id) => document.getElementById(id);

const MODES = [
  ["focused", "One at a time", "The session you're using, or the last one you prompted"],
  ["combined", "All in one card", "Names every agent, and describes the one you're using"],
  ["rotate", "Take turns", "Switches between your sessions every 15 seconds"],
];
const DETAILS = [
  ["model", "Model"],
  ["project", "Project folder"],
  ["subagents", "Subagents at work"],
  ["tokens", "Tokens used", "Added up from the agent's own record of the session, leaving out text it re-reads"],
  ["timer", "Time since the session started"],
  ["title", "Session title", "Often based on your prompt, so it can hint at what you asked"],
  ["file", "File name"],
  ["branch", "Git branch"],
  ["connector", "Connector name"],
  [
    "button",
    "“Get your own” button",
    "Leads other people to this plugin. Discord does not show you the button on your own card",
  ],
];
const SUMMARY_WARNING = [
  "This reads what you type to Claude, and Claude's notes on its steps, so it is much more likely to reveal what you asked for.",
  "Your words are not shown as you typed them, but anyone who can see your Discord activity can read the summary. " +
    "To keep a project out of it, hide its details under Projects.",
  "It uses a little of your Claude plan, never API credits: Claude Haiku writes at most one line a minute, " +
    "and stops when your plan is nearly used up. It starts with your next prompt.",
];
const RULES = [
  ["show", "Show"],
  ["rename", "Show another name"],
  ["private", "Hide its details"],
  ["exclude", "Never show it"],
];
const LINES = [
  ["details", "First line"],
  ["state", "Second line"],
  ["state_with_others", "Second line, all in one"],
  ["hover", "Pointing at the logo"],
];

let settings;
let view;

/** Text always goes in as text: titles and folder names are not ours. */
function make(tag, props = {}, ...children) {
  const element = Object.assign(document.createElement(tag), props);
  element.append(...children);
  return element;
}

let waiting;
function save(delay = 0) {
  clearTimeout(waiting);
  waiting = setTimeout(() => ask("/save", settings), delay);
}

async function fetchJson(path, input) {
  const send = input === undefined ? {} : { method: "POST", body: JSON.stringify(input) };
  const answer = await fetch(path, { ...send, headers: { Authorization: key } });
  if (!answer.ok) throw new Error(await answer.text());
  return answer.json();
}

async function ask(path, input) {
  try {
    await fetchJson(path, input);
    $("failure").textContent = "";
    await look();
  } catch (why) {
    $("failure").textContent = why.message;
  }
}

function toggle(checked, onChange, label) {
  const input = make("input", { type: "checkbox", checked });
  input.setAttribute("role", "switch");
  if (label) input.setAttribute("aria-label", label);
  input.addEventListener("change", () => {
    onChange(input.checked);
    save();
  });
  return input;
}

function field(value, placeholder, onInput, label) {
  const input = make("input", { type: "text", value, placeholder, spellcheck: false });
  if (label) input.setAttribute("aria-label", label);
  input.addEventListener("input", () => {
    onInput(input.value.trim());
    save(400);
  });
  return input;
}

function name(text, hint) {
  return make("span", {}, text, ...(hint ? [make("small", { textContent: hint })] : []));
}

function drawForm(facts) {
  const { card } = settings;
  $("mode").replaceChildren(
    // One card for all agents says nothing more while there is only one.
    ...MODES.filter(([id]) => id !== "combined" || facts.agents.length > 1).map(([id, text, hint]) => {
      const input = make("input", { type: "radio", name: "mode", checked: card.mode === id });
      input.addEventListener("change", () => {
        card.mode = id;
        save();
      });
      return make("label", { className: "row" }, name(text, hint), input);
    }),
  );
  $("show").replaceChildren(
    ...DETAILS.map(([id, text, hint]) =>
      make("label", { className: "row" }, name(text, hint), toggle(card.show[id], (on) => (card.show[id] = on))),
    ),
  );
  $("summary").replaceChildren(
    make(
      "label",
      { className: "row" },
      name("Describe the whole task", "“🔐 Fixing the login page” instead of “✏️ Editing”, with an emoji that suits the task"),
      toggle(card.summary, (on) => (card.summary = on)),
    ),
    ...SUMMARY_WARNING.map((text, i) => make("p", { className: i ? "hint" : "hint warning", textContent: text })),
  );
  for (const group of ["yours", "theirs"]) {
    $(group).replaceChildren(...facts[group].map(message));
  }
  $("variables").textContent = facts.variables.map((v) => `{${v}}`).join(", ");
  $("lines").replaceChildren(
    ...LINES.map(([id, text]) =>
      make("label", { className: "row named" }, name(text), field(card.lines[id], "", (v) => (card.lines[id] = v))),
    ),
  );
  $("pictures").replaceChildren(
    ...facts.agents.map((agent) =>
      make(
        "label",
        { className: "row named" },
        name(agent.name),
        field(card.pictures[agent.id] ?? "", "https://", (link) => {
          if (link.startsWith("https://")) card.pictures[agent.id] = link;
          else delete card.pictures[agent.id];
        }),
      ),
    ),
  );
  $("application").replaceChildren(
    make(
      "label",
      { className: "row named" },
      name("Application ID"),
      field(settings.application ?? "", "Shared application", (id) => (settings.application = id || null)),
    ),
  );
}

function message({ id, text, badge }) {
  const rule = () => (settings.card.behaviours[id] ??= { enabled: true, text: null });
  const { enabled, text: own } = settings.card.behaviours[id] ?? { enabled: true, text: null };
  const words = field(own ?? "", text, (value) => (rule().text = value || null), `Text for ${text}`);
  words.disabled = !enabled;
  const on = toggle(
    enabled,
    (value) => {
      rule().enabled = value;
      words.disabled = !value;
    },
    `Show ${text}`,
  );
  return make("div", { className: "row" }, make("img", { src: badge, alt: "" }), words, on);
}

let drawnProjects;
function drawProjects() {
  const key = view.projects.join("\n");
  if (key === drawnProjects) return;
  drawnProjects = key;
  $("no-projects").hidden = view.projects.length > 0;
  $("projects").replaceChildren(...view.projects.map(project));
}

function project(folder) {
  const { projects } = settings.card;
  // The settings may hold the name in another letter case.
  const key = Object.keys(projects).find((k) => k.toLowerCase() === folder.toLowerCase()) ?? folder;
  const rule = projects[key] ?? "show";
  const kind = typeof rule === "string" ? rule : "rename";
  const set = () => {
    projects[key] = select.value === "rename" ? { rename: other.value.trim() || "A project" } : select.value;
    other.hidden = select.value !== "rename";
  };
  const other = field(rule.rename ?? "", "Name to show", set, `Name to show for ${folder}`);
  const select = make("select", {}, ...RULES.map(([value, text]) => make("option", { value, textContent: text })));
  select.value = kind;
  select.setAttribute("aria-label", `What to show of ${folder}`);
  select.addEventListener("change", () => {
    set();
    save();
  });
  other.hidden = kind !== "rename";
  return make("div", { className: "row" }, name(folder), other, select);
}

const clock = (time) => new Date(time).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
const STATES = {
  off: () => "Off. Nothing is sent to Discord.",
  paused: () => `Paused until ${clock(view.pausedUntil)}.`,
  "no-agents": () => "On. Your card appears when an agent runs.",
  "no-discord": () => "Waiting for the Discord app.",
  shown: () => "Showing on your profile.",
  problem: () => view.state.why,
};

function setPicture(image, link) {
  image.hidden = !link;
  if (link && image.src !== link) image.src = link;
}

function drawView() {
  const { card } = view;
  $("caption").textContent = view.example ? "Example card" : "Your card right now";
  for (const line of ["name", "details", "state"]) {
    // Long lines are cut off, as on Discord. Pointing at one shows all of it.
    $(line).textContent = $(line).title = card[line] ?? "";
  }
  setPicture($("large"), card.large_image);
  setPicture($("small"), card.small_image);
  $("large").title = card.large_text ?? "";
  $("small").title = card.small_text ?? "";
  $("button").hidden = !card.button;
  $("button").textContent = card.button?.label ?? "";
  if (card.button) $("button").href = card.button.link;
  $("share").checked = view.settings.share;
  $("status").textContent = STATES[view.state.kind]();
  $("status").dataset.kind = view.state.kind;
  $("pause").hidden = !view.settings.share;
  for (const button of $("pause").children) {
    button.hidden = (button.dataset.minutes === "0") !== Boolean(view.pausedUntil);
  }
  drawProjects();
  drawTimer();
}

function drawTimer() {
  const start = view?.card.started_at;
  if (!start) {
    $("timer").textContent = "";
    return;
  }
  const seconds = Math.max(0, Math.floor((Date.now() - start) / 1000));
  const two = (n) => String(n).padStart(2, "0");
  const hours = Math.floor(seconds / 3600);
  const minutes = Math.floor(seconds / 60) % 60;
  const rest = two(seconds % 60);
  $("timer").textContent = hours ? `${hours}:${two(minutes)}:${rest}` : `${minutes}:${rest}`;
}

$("share").addEventListener("change", (event) => {
  ask("/share", event.target.checked);
});
$("pause").addEventListener("click", ({ target }) => {
  if (target.dataset.minutes) ask("/pause", Number(target.dataset.minutes));
});

async function look() {
  view = await fetchJson("/view");
  drawView();
}

const ASLEEP = "This page has stopped. Open the settings again from your agent.";

/** Opening the settings again replaces a page that is already open. */
const pages = new BroadcastChannel("settings");
pages.addEventListener("message", () => close());
pages.postMessage("newer");

/**
 * This page keeps the helper awake. Without one it is of no more use, since the
 * next helper has another address. Browsers may refuse to close it, so it says so.
 */
let missed = 0;
async function keepLooking() {
  try {
    await look();
    missed = 0;
    document.body.inert = false;
    if ($("failure").textContent === ASLEEP) $("failure").textContent = "";
  } catch {
    document.body.inert = true;
    $("failure").textContent = ASLEEP;
    missed += 1;
    if (missed === 4) close();
  }
  setTimeout(keepLooking, 700);
}

try {
  const facts = await fetchJson("/facts");
  view = await fetchJson("/view");
  settings = structuredClone(view.settings);
  drawForm(facts);
  setInterval(drawTimer, 1000);
} catch {
  // Said by the first look.
}
keepLooking();
