// Runs the real program the way an agent does, against a pretend Discord, and
// clicks through the settings page in a browser without a window. Nothing reaches a real
// Discord profile, and your own settings are not touched.
//
//   node crates/presence/tests/whole.mjs <agent-presence.exe> [screenshot folder]
import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { appendFileSync, existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { homedir, tmpdir } from "node:os";
import { join } from "node:path";

const [program, pictures] = process.argv.slice(2);
/**
 * A browser that has no window or tab strip. Windows lists Edge's tabs in
 * Alt-Tab, and after runs with a hidden Edge, dead tabs seemed to stay there.
 * To get this one:
 *   npx @puppeteer/browsers install chrome-headless-shell@stable --path "$HOME/.cache/puppeteer"
 */
const BROWSER = process.env.HEADLESS_SHELL ?? newestHeadlessShell();
const home = mkdtempSync(join(tmpdir(), "agent-presence-"));
const pipe = `\\\\.\\pipe\\agent-presence-test-${process.pid}`;
const PORT = 9337;
const addressFile = join(home, "address");
const record = join(home, "record.jsonl");
const env = {
  ...process.env,
  AGENT_PRESENCE_HOME: home,
  AGENT_PRESENCE_PIPE: `${pipe}-hooks`,
  AGENT_PRESENCE_DISCORD: `${pipe}-discord-`,
  AGENT_PRESENCE_ADDRESS_FILE: addressFile,
};
const pause = (ms) => new Promise((done) => setTimeout(done, ms));
const step = (text) => console.log(`ok  ${text}`);

async function until(what, check, limit = 12_000) {
  const end = Date.now() + limit;
  let last;
  while (Date.now() < end) {
    try {
      last = await check();
      if (last) return last;
    } catch (why) {
      last = why;
    }
    await pause(100);
  }
  assert.fail(`${what}: never happened, last saw ${last}`);
}

// A pretend Discord.
const discord = { visits: 0, card: undefined, application: undefined, lines: new Set() };
let server;
function openDiscord() {
  server = createServer((line) => {
    discord.visits += 1;
    discord.lines.add(line);
    let held = Buffer.alloc(0);
    const say = (message) => {
      const body = Buffer.from(JSON.stringify(message));
      const head = Buffer.alloc(8);
      head.writeUInt32LE(1, 0);
      head.writeUInt32LE(body.length, 4);
      line.write(Buffer.concat([head, body]));
    };
    line.on("error", () => {});
    line.on("close", () => discord.lines.delete(line));
    line.on("data", (data) => {
      held = Buffer.concat([held, data]);
      while (held.length >= 8 && held.length >= 8 + held.readUInt32LE(4)) {
        const end = 8 + held.readUInt32LE(4);
        const greeting = held.readUInt32LE(0) === 0;
        const message = JSON.parse(held.subarray(8, end));
        held = held.subarray(end);
        if (greeting) {
          discord.application = message.client_id;
          say({ cmd: "DISPATCH", evt: "READY", data: {} });
        } else {
          discord.card = message.args.activity ?? null;
          say({ cmd: message.cmd, evt: null, data: {}, nonce: message.nonce });
        }
      }
    });
  }).listen(`${pipe}-discord-0`);
}
function closeDiscord() {
  for (const line of discord.lines) line.destroy();
  server?.close();
}
const sent = (what, check, limit) => until(what, () => check(discord.card), limit);

function claude(event, more = {}) {
  const input = {
    hook_event_name: event,
    session_id: "s1",
    cwd: "C:\\work\\acme",
    transcript_path: record,
    ...more,
  };
  const run = spawnSync(program, ["hook", "claude"], { env, input: JSON.stringify(input) });
  assert.equal(run.status, 0);
}

const quit = () => spawnSync(program, ["quit"], { env });
const helperRuns = () => !!spawnSync("powershell.exe", [
  "-NoProfile",
  "-Command",
  `Get-Process agent-presence -ErrorAction Ignore | Where-Object Path -like '${home}*' | ForEach-Object Id`,
], { encoding: "utf8" }).stdout.trim();

/** Asks for the settings the way the plugin's command does. */
async function askForSettings() {
  rmSync(addressFile, { force: true });
  spawnSync(program, ["settings"], { env });
  return until("the settings open", () => existsSync(addressFile) && readFileSync(addressFile, "utf8"));
}

function newestHeadlessShell() {
  const folder = join(homedir(), ".cache", "puppeteer", "chrome-headless-shell");
  const versions = existsSync(folder) ? readdirSync(folder) : [];
  const newest = versions.sort((a, b) => a.localeCompare(b, "en", { numeric: true })).at(-1);
  assert.ok(newest, "chrome-headless-shell is missing. The top of whole.mjs says how to get it.");
  return join(folder, newest, "chrome-headless-shell-win64", "chrome-headless-shell.exe");
}

let browser;
/** Asks the browser to close, so that everything it started closes too. */
async function closeBrowser() {
  if (!browser) return;
  const gone = new Promise((done) => browser.once("exit", done));
  try {
    const { webSocketDebuggerUrl } = await (await fetch(`http://127.0.0.1:${PORT}/json/version`)).json();
    const socket = new WebSocket(webSocketDebuggerUrl);
    await new Promise((done, fail) => {
      socket.addEventListener("open", done);
      socket.addEventListener("error", fail);
    });
    socket.send(JSON.stringify({ id: 1, method: "Browser.close" }));
  } catch {
    browser.kill();
  }
  await Promise.race([gone, pause(5000).then(() => browser.kill())]);
}

/** Opens the settings page and returns ways to use it. */
async function openPage(address) {
  browser ??= spawn(
    BROWSER,
    [
      `--remote-debugging-port=${PORT}`,
      `--user-data-dir=${join(home, "browser")}`,
      "--window-size=1000,760",
      "--no-first-run",
      "about:blank",
    ],
    { stdio: "ignore" },
  );
  const page = await until("a browser tab", async () => {
    const url = `http://127.0.0.1:${PORT}/json/new?${encodeURIComponent(address)}`;
    return (await fetch(url, { method: "PUT" })).json();
  });
  const socket = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise((done) => socket.addEventListener("open", done));
  const answers = new Map();
  socket.addEventListener("message", ({ data }) => {
    const message = JSON.parse(data);
    answers.get(message.id)?.(message.result);
  });
  const send = (method, params = {}) =>
    new Promise((done) => {
      const id = answers.size + 1;
      answers.set(id, done);
      socket.send(JSON.stringify({ id, method, params }));
    });
  const run = async (expression) => {
    const answer = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
    if (answer.exceptionDetails) throw new Error(JSON.stringify(answer.exceptionDetails));
    return answer.result.value;
  };
  const find = (what) => `document.querySelector(${JSON.stringify(what)})`;
  await until("the form is drawn", () => run(`${find("#theirs .row")} !== null`));
  return {
    isOpen: async () => {
      const open = await (await fetch(`http://127.0.0.1:${PORT}/json/list`)).json();
      return open.some(({ id }) => id === page.id);
    },
    run,
    text: (what) => run(`${find(what)}.textContent`),
    click: (what) => run(`${find(what)}.click()`),
    scrollTo: (what) => run(`${find(what)}.scrollIntoView()`),
    type: (what, value) =>
      run(`(() => {
        const element = ${find(what)};
        element.value = ${JSON.stringify(value)};
        const kind = element.tagName === "SELECT" ? "change" : "input";
        element.dispatchEvent(new Event(kind, { bubbles: true }));
      })()`),
    picture: async (name) => {
      if (!pictures) return;
      await pause(1500);
      const { data } = await send("Page.captureScreenshot", { format: "png" });
      writeFileSync(join(pictures, `${name}.png`), Buffer.from(data, "base64"));
    },
  };
}

let failed = false;
try {
  // Whoever is or is not at the keyboard must not change the outcome.
  const off = { enabled: false, text: null };
  const card = {
    away_after_secs: 1e9,
    hide_after_secs: 1e9,
    behaviours: { prompting: off, dictating: off, talking: off },
  };
  writeFileSync(join(home, "settings.json"), JSON.stringify({ card }));
  openDiscord();
  const address = await askForSettings();
  let page = await openPage(address);

  await until("the example card", async () => (await page.text("#caption")) === "Example card");
  assert.match(await page.text("#details"), /Editing in my-project/);
  assert.equal(await page.text("#state"), "👥 1 subagent · Opus 5.6 · 48k tokens");
  step("an example shows before any agent runs");

  claude("UserPromptSubmit", { prompt: "SECRET" });
  await until("the live card", async () => (await page.text("#details")) === "🧠 Thinking in acme");
  assert.equal(await page.text("#caption"), "Your card right now");
  await pause(1500);
  assert.equal(discord.visits, 0);
  assert.equal(await page.text("#status"), "Off. Nothing is sent to Discord.");
  step("the live card shows on the page while Discord hears nothing");

  await page.click("#share");
  await sent("the card", (c) => c?.details === "🧠 Thinking in acme");
  assert.equal(discord.application, "1585806931854106646");
  await until("shown", async () => (await page.text("#status")) === "Showing on your profile.");
  await page.picture("on");
  step("switching it on sends the card");

  await page.type(`#theirs input[placeholder$="Thinking"]`, "Cooking");
  await sent("the new text", (c) => c?.details === "Cooking in acme");
  step("custom text reaches Discord");

  await page.type("#projects select", "rename");
  await page.type("#projects input", "Side project");
  await sent("the new name", (c) => c?.details === "Cooking in Side project");
  await page.type("#projects select", "exclude");
  await sent("the card goes", (c) => c === null);
  await until("the example", async () => (await page.text("#caption")) === "Example card");
  await page.type("#projects select", "show");
  await sent("the card returns", (c) => c?.details === "Cooking in acme");
  step("a project can be renamed, kept off Discord, and shown again");

  await page.click(`#pause [data-minutes="30"]`);
  await sent("the pause", (c) => c === null);
  await until("paused", async () => (await page.text("#status")).startsWith("Paused until "));
  await page.click(`#pause [data-minutes="0"]`);
  await sent("the end of the pause", (c) => c?.details === "Cooking in acme");
  step("pausing takes the card away, resuming brings it back");

  closeDiscord();
  await until("noticed", async () => (await page.text("#status")) === "Waiting for the Discord app.");
  discord.card = undefined;
  openDiscord();
  await sent("the card returns by itself", (c) => c?.details === "Cooking in acme", 25_000);
  step("the card survives Discord restarting");

  const edit = { file_path: "C:\\work\\acme\\main.rs", new_string: "SECRET" };
  claude("PreToolUse", { tool_name: "Edit", tool_input: edit });
  await sent("the edit", (c) => c?.details === "✏️ Editing in acme");
  await page.click("details summary");
  await page.scrollTo("details");
  await page.picture("advanced");
  await page.scrollTo("#yours");
  await page.picture("messages");

  const usage = { input_tokens: 20, cache_creation_input_tokens: 3000, output_tokens: 400 };
  const reply = { id: "m1", content: "SECRET", usage: { ...usage, cache_read_input_tokens: 90_000 } };
  const line = `${JSON.stringify({ message: reply })}\n`;
  appendFileSync(record, line + line);
  claude("SubagentStart", { agent_id: "a1" });
  claude("PreToolUse", { tool_name: "Edit", tool_input: edit });
  await sent("the second line", (c) => c?.state === "👥 1 subagent · 3k tokens");

  const ask = (what, input) => {
    const run = spawnSync(program, ["summary", what], { env, input: JSON.stringify(input) });
    assert.equal(run.status, 0);
    return run.stdout.toString().trim();
  };
  const place = { cwd: "C:\\work\\acme", root: "C:\\work\\acme" };
  const summarize = (line) => ask("show", { session: "s1", at: Date.now(), line });
  assert.equal(ask("wanted", place), "");
  summarize("🔐 Fixing the login page");
  await pause(1500);
  assert.equal(discord.card.details, "✏️ Editing in acme");
  assert.match(await page.text("#summary"), /much more likely to reveal what you asked for/);
  await page.click("#summary input");
  await sent("the summary", (c) => c?.details === "🔐 Fixing the login page in acme");
  assert.match(discord.card.assets.small_text, /Editing/);
  await until("the answer changes", () => ask("wanted", place) === "yes");
  await page.scrollTo("#summary");
  await page.picture("summary");
  summarize("Sending C:\\work\\SECRET to someone");
  await sent("the usual text", (c) => c?.details === "✏️ Editing in acme");
  summarize("🔐 Fixing the login page");
  await sent("the summary again", (c) => c?.details === "🔐 Fixing the login page in acme");
  await page.click("#summary input");
  await sent("the usual text again", (c) => c?.details === "✏️ Editing in acme");
  await until("no more summaries wanted", () => ask("wanted", place) === "");
  step("a summary shows only while it is switched on, and a bad one never does");

  await page.scrollTo("#show");
  await page.click("#show label:nth-child(4) input");
  await sent("no tokens", (c) => c?.state === "👥 1 subagent");
  step("tokens and subagents show, and can be switched off");

  assert.equal(discord.card.buttons, undefined);
  await page.click("#show label:last-child input");
  const button = { label: "Get your own Claude Code status", url: "https://github.com/kingslayerrq/agent-presence" };
  const [shown] = (await sent("the button", (c) => c?.buttons && c)) && discord.card.buttons;
  assert.deepEqual(shown, button);
  await until("the preview", async () => (await page.text("#button")) === button.label);
  assert.equal(await page.run(`document.querySelector("#button").href`), button.url);
  await page.scrollTo("#show label:nth-last-child(3)");
  await page.picture("button");
  await page.click("#show label:last-child input");
  await sent("no button", (c) => c && !c.buttons);
  step("the button shows only while it is switched on");

  const origin = new URL(address).origin;
  for (const headers of [{}, { Authorization: "guess" }]) {
    assert.equal((await fetch(`${origin}/view`, { headers })).status, 403);
    const change = { method: "POST", body: "false", headers };
    assert.equal((await fetch(`${origin}/share`, change)).status, 403);
  }
  step("nothing without the key can read or change the settings");

  const older = page;
  page = await openPage(await askForSettings());
  await until("the older page closes", async () => !(await older.isOpen()));
  assert.ok(await page.isOpen());
  step("opening the settings again leaves one page open");

  await page.click(`#pause [data-minutes="30"]`);
  await sent("the pause", (c) => c === null);
  quit();
  await until("the line to Discord closes", () => discord.lines.size === 0);
  await until("the page says so", async () => (await page.text("#failure")).startsWith("This page has stopped."));
  await until("the helper leaves", () => !helperRuns());
  await until("the page closes", async () => !(await page.isOpen()));
  step("the helper stops, and a page left open says so and closes");

  discord.card = undefined;
  claude("UserPromptSubmit", { prompt: "SECRET" });
  await until("the helper returns", helperRuns);
  page = await openPage(await askForSettings());
  await until("still paused", async () => (await page.text("#status")).startsWith("Paused until "));
  assert.equal(discord.card, undefined);
  await page.click(`#pause [data-minutes="0"]`);
  await sent("the card", (c) => c?.details === "Cooking in acme" && c.state === undefined);
  step("the next hook starts it again, with the same settings and the same pause");

  const saved = readFileSync(join(home, "settings.json"), "utf8");
  assert.equal(JSON.parse(saved).share, true);
  assert.ok(!saved.includes("SECRET"));
  console.log("everything passed");
} catch (why) {
  failed = true;
  console.error(why);
} finally {
  quit();
  await closeBrowser();
  closeDiscord();
  await pause(1500);
  rmSync(home, { recursive: true, force: true, maxRetries: 10, retryDelay: 300 });
  process.exit(failed ? 1 : 0);
}
