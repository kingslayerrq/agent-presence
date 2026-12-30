# Agent Presence: design

One Discord Rich Presence card for the coding agents you run: Claude Code now, and GitHub Copilot CLI, Cursor, Grok Build and Muse Code later.

## Why build it

The existing tools we could read each cover one agent. `claude-rpc` covers Claude Code; `codex-rpc` covers Codex on Windows. None of them says how several live sessions share a card, and none notices what *you* are doing (prompting, dictating, talking). Two similar projects could not be loaded, so this is not a complete survey.

## Form: a plugin for each agent, sharing one hidden helper

A tray app came first and worked, but an app to install and look after is a lot for a status card. Now you add a plugin in Claude Code, and that is all.

- **One small program** (Rust, 1.5 MB, Windows first) inside the plugin does everything. macOS and Linux come later; only `crates/signals` and starting the helper are specific to Windows.
- **The helper** is that same program, started by the first hook that finds none running. It has no window or tray icon. It leaves when no agent has done anything for an hour, or two minutes after the last session ends.
- **One helper for all agents.** Discord shows one card, and something has to choose which agent it is about. Typing, dictating, talking and the active window also come from Windows, not from hooks, so something has to keep running to see them.
- **Settings** are a web page the helper serves to your own browser, opened with `/agent-presence:settings`. It opens by itself once, the first time, because nothing shows until you switch it on.

Ideas taken from other projects: one Discord connection shared by every source, most recent active one wins (cord.nvim); per-app overrides (Music Presence); visual settings instead of a config file (discord-rich-presence-plex); hooks, templates, live preview and per-project privacy (claude-rpc); a large `{variable}` vocabulary (vscord).

## How it works

```
agent hook -> agent-presence.exe hook -> named pipe -> agent-presence.exe helper -> Discord (local connection)
                 (strips private data)                    ^            ^
                                     Windows signals: active      token counts from the
                                     window, mic, input           agent's own session record
```

- **The hook** (`crates/hook`) reads the hook's JSON, keeps only safe fields, sends them and always exits 0. Only the hook that starts the helper takes longer than a moment, and the agent does not wait for that one.
- **The helper** (`crates/presence`) runs from a copy in `~/.agent-presence/bin`, so it never stops an agent from updating or removing its plugin. Of two versions, the newer one stays.
- **Adapters**, one per agent, translate that agent's events into a shared event format.
- **Session store** tracks each session: agent, model, project, title, branch, file, current behaviour, subagents, tokens, start time, last activity.
- **Card builder** (`crates/core`) picks sessions by display mode, applies privacy rules and templates, and chooses artwork.
- **Discord client** (`crates/discord`) holds the connection and sends at most one update every 4 seconds, latest wins. Discord documents 5 updates per 20 seconds for its gateway and gives no figure for local connections.
- **One Discord application for everyone.** Its ID is built in and is not a secret, so people who install the plugin create nothing. Anyone can enter an ID of their own instead.

## The second line

`👥 2 subagents · Opus 5.6 · 48k tokens · Fix the login page`

- **Subagents** show while any are at work, unless the first line already says so.
- **Tokens** are what the session has used so far, its subagents included for Claude Code. Text the model re-reads from its cache is left out, because it would dwarf everything else.
- The counts come from the record each agent keeps of its own session. No hook carries them. Claude Code's record does not say how much of a limit is used, so limits are not shown.

## The button

Off by default, because it advertises: `Get your own Claude Code status`, with a link to this repository. The README has the picture and the install steps, and never goes out of date. Discord shows a card's buttons to everyone but its owner, so the settings page's preview is the only place where the owner sees it.

## Smart summary

Off by default. It replaces the first line's activity with a few words about the whole task: `🔐 Fixing the login page in my-project`. The badge still says which step it is.

- **Where it runs.** `plugin/hooks/summary.ts` is a hooks module, so it runs inside Claude Code and calls the model with the session's own sign-in. That is the documented way for a plugin to use someone's plan. The program itself never signs in to anything and never sees a prompt.
- **What the model reads:** the last two prompts, because "go on" means nothing alone, and Claude's own descriptions of its last eight steps. No replies, commands or files.
- **When it asks:** five seconds after a prompt, then at most once a minute while there are new steps. Not without a Claude plan, and not past 90% of a limit, so it can never cost extra.
- **Before that,** `agent-presence.exe summary wanted` says whether anyone would see the result: sharing on, not paused, and the project neither renamed, private nor excluded.
- **Before the card,** `checked_summary` in `crates/core` drops a line that is not three to ten plain words starting with a verb in -ing, with at most one emoji before and one after. A line without an emoji gets ✨. Discord documents no formatting for card text, so markdown is not used. The model is told these rules too and sometimes breaks them. The card then shows its usual text.
- **It ends** with the next prompt, which may be about something else. Waiting for you, finishing and errors always show their own text.

## Display modes

| Mode | Behaviour |
|---|---|
| **Focused** (default) | Only the agent whose window is active, otherwise the most recent |
| **Combined** | Names every active agent, and describes the session you are using |
| **Rotate** | Cycles through active sessions |

A card per agent was tried and dropped: Discord accepted two cards at once but only one was seen on the profile.

Limit: Windows reports the active *window*, not which session is open inside it. With several sessions in one window, the most recently used one wins.

## Artwork

A card has one large image and one small corner badge.

- **Large:** a picture of the agent the card is about.
- **Where they live:** in this repository's `art` folder, as our own drawings, which Discord loads through jsDelivr. Anthropic, OpenAI and GitHub ask for permission before their logos are used. Each picture is a setting that holds a link, so people can put another in its place.
- **Small:** the current behaviour's emoji as a picture, from Twemoji (CC BY 4.0, so the public release must credit it).
- **Animated badges** need images hosted at a URL, because uploaded ones cannot be animated. Test first.


## Behaviours

Every message is an editable template with an on/off switch.

### What you are doing

| Behaviour | Default text | Detected by |
|---|---|---|
| Prompting | ⌨️ Writing a prompt | Agent window in front, and input that was not the mouse, several times within 3 seconds. Lasts through pauses of 8 seconds, and ends when the prompt is sent |
| Dictating | 🎙️ Dictating a prompt | Agent app has a microphone open and does not speak back |
| Talking | 🗣️ Talking to Claude | Agent app has a microphone open and has made sound for more than a second, so a chime does not count |
| Reading | 👀 Reading the reply | Turn finished, agent window active |
| Approving | ✋ Reviewing a permission | Permission event |
| Answering | 💬 Answering a question | Question tool |
| Reviewing a plan | 🗺️ Reviewing a plan | Plan tool |
| Juggling | 🤹 Running 3 agents | Three or more busy sessions |
| Away | 🌙 Away, agent still working | No input for a while, agent busy |
| Idle | 💤 Idle | No input, no agent busy |

Prompting, dictating and talking are inferred (`crates/signals`). None of the agents' docs we read exposes voice state. The helper never learns which keys you press and never hears audio. It asks Windows when the last input was, when the mouse last did something, which programs have a microphone open, and whether an agent's app is making sound. It never asks for keyboard events and never opens a microphone.

### What the agent is doing

| Behaviour | Default text |
|---|---|
| Thinking | 🧠 Thinking |
| Editing / writing | ✏️ Editing {file} |
| Reading | 📖 Reading {file} |
| Searching code | 🔎 Searching the codebase |
| Running a command | 💻 Running a command |
| Testing | 🧪 Running tests |
| Building | 🏗️ Building |
| Installing packages | 📦 Installing packages |
| Git / pull request | 🌿 Committing, 🚀 Pushing, 🔀 Opening a pull request |
| Web research | 🌐 Researching the web |
| Using a connector | 🔌 Using {connector} |
| Running subagents | 👥 Directing {n} subagents |
| Compacting | 🗜️ Tidying its memory |
| Interrupted / failed | 🛑 Interrupted, ⚠️ Hit an error |
| Finished | ✅ Finished |

Commands are sorted into these groups inside the hook. The command text itself is never sent on.

## Privacy

- **Never leaves the hook** (the smart summary, which has its own section, reads prompts in Claude Code itself): prompt text, replies, tool output, command text, email address, full paths. The one exception is where the agent keeps its session record. The helper gets that path to count tokens, and it goes no further.
- **Session records** also hold prompts and replies. The helper takes only the counts out of them, and does not open them while "Tokens used" is off.
- **On by default, each with its own switch:** model, project folder, subagents, tokens, timer.
- **Off by default:** smart summary, session title, branch, file name, connector name.
- **Per project:** show; rename (also drops title, branch and file, which often repeat the real name); private (agent and activity only); or exclude (never shown or counted).
- If any project is restricted, a session whose project is unknown is treated as private.
- **Off until you turn it on:** nothing reaches Discord until "Show on Discord" is switched on in the settings.
- **Pause** for 30 minutes or 2 hours, or switch it off. Either takes the card away at once, and a pause lasts even if the helper restarts.
- **If the settings file is damaged,** the helper falls back to its defaults, so sharing is off, and keeps the damaged file for repair.
- **The settings page** is reachable only from this computer. Every request needs a key that only the page we opened was given, so other websites and programs that do not have it are refused. Opening the settings again closes a page that is already open, and a page whose helper has gone closes itself.
- No telemetry. The helper itself only talks to the local Discord app. While the settings page is open, the preview loads the logos and badges from jsDelivr, the same links Discord uses.

Session titles are usually written from your prompts, so a title can hint at what you asked. The switch sits next to the preview for that reason. The hook opens the session record to find a title only while titles are switched on. Some titles are the prompt itself, so the hook compares each title with the start of the conversation and drops any that copies it. Sharing a phrase with the prompt is allowed. Codex's database title is never used, because it is nearly always the first prompt.

## Agent support

| Agent | Connected by | Notes |
|---|---|---|
| Claude Code | Plugin (`plugin/.claude-plugin`) | Hooks run in the terminal, desktop app and IDEs |
| Codex | Dropped on 2026-12-24 | See below |
| Copilot CLI | Plugin, not built | Hooks block the agent and carry no model name |
| Cursor and Grok Build | One plugin system, not built | Grok also runs Claude's hooks. The `GROK_*` variables identify those calls so they are not counted twice |
| Muse Code | Not checked | Hook input is undocumented and it is not installed here, so it comes last |

**Why Codex was dropped.** 0.2.0 and 0.3.0 supported it. Codex fingerprints a whole plugin and stops trusting its hooks when any file in it changes, even the README, so every update needed the hooks allowed again by hand. Hooks in `~/.codex/hooks.json` are fingerprinted by their command alone and would need allowing once, but the owner chose to drop Codex instead. The code is in the history before 0.4.0.

## Build order

1. **Discord test.** Done, except buttons and animated images.
2. **Core, Claude Code, settings, Windows signals.** Done.
3. **Plugins with a hidden helper, tokens and subagents.** Done.
4. **Copilot, Cursor, Grok,** then Muse.
5. **Public release:** README, licence, own artwork, emoji credit, and the built program in the repository, since agents install plugins straight from there.

## Checking it works

- `cargo test --workspace` feeds scrubbed hook events through the core, puts marker text in every private field and fails if any reaches the helper, and runs the real program: hooks start exactly one helper, and it can be stopped.
- `claude plugin test plugin` checks when a summary is asked for, and what the model gets to read.
- `node crates/presence/tests/whole.mjs <agent-presence.exe>` runs everything against a pretend Discord and clicks through the settings page.
- Try the plugin alone: `claude --plugin-dir ./plugin`.

## Not yet proven

- Animated images and buttons on the card.
- Dictating and talking in the real Claude app. The first try was reported as working, but the live record showed no microphone use.

Proven with a real card on 2026-12-24: Discord's local connection accepts a custom card name, images from web links, start times in milliseconds, and showing the activity line in the member list (`status_display_type` 2).

Seen live on 2026-12-24: prompting in the real Claude app, and the plugin driving the real card from the Claude desktop app.

Known limits:

- When you approve a permission, no hook says so, so the card shows "Reviewing a permission" until that tool finishes.
- "Reviewing a permission" can flash up when an agent approves something by itself. The card waits three seconds before saying it.
- The apps are more than their coding sessions. Typing or talking in an ordinary chat in the Claude app counts for the coding session you prompted last.
- Scrolling with the keyboard counts as typing.

- After an hour without a hook the helper leaves, so the timer starts again at the next one.

## Practical notes

- Everything we keep is in `~/.agent-presence`: `settings.json`, which holds only what differs from the defaults, and the helper's copy in `bin`.
- Claude Code reads a plugin added from a local folder straight from that folder.
- Release build: `cargo build --release -p agent-presence`, then copy the program to `plugin/program`. claude.ai refuses plugins that have a `bin` folder.
- `agent-presence.exe quit` stops the helper. The next hook starts it again.
- Build output runs to gigabytes. If the project is in a synced folder, set `target-dir` in `.cargo/config.toml` (ignored by git) to a folder outside it.
- Release builds use `trim-paths`, because Rust otherwise writes the paths of the computer that built it into the program.
