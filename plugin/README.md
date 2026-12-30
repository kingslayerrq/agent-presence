# Agent Presence

Shows what your coding agent is doing on your Discord profile: the activity, the project, the model, how many subagents are working, and the tokens used. Windows only.

![An example card: Claude Code, Editing in my-project, 2 subagents, Opus 5.6, 48k tokens](https://raw.githubusercontent.com/kingslayerrq/agent-presence/main/docs/card.png)

## Start

1. Install the plugin and start a new session. A settings page opens in your browser the first time.

   ```
   /plugin install agent-presence --marketplace kingslayerrq/agent-presence
   ```

2. Turn on **Show on Discord**. Nothing reaches Discord before that.
3. Keep the Discord desktop app running, with activity sharing on.

## Examples

- **Show what you are working on.** Ask Claude to "add a test for the login page". While it works, the card moves through "🧠 Thinking in my-project", "✏️ Editing in my-project" and "🧪 Running tests in my-project".
- **Show a team of agents.** Ask Claude to "review this change with three subagents". The card says "👥 Directing 3 subagents in my-project".
- **Describe the whole task.** Switch on **Smart summary** in the settings, and the card says "🔐 Fixing the login page in my-project" instead of naming each step. Read the warning next to it first: it is much more likely to reveal what you asked for.
- **Keep a project private.** Run `/agent-presence:settings`, find the project in the list, and rename it, hide its details, or never show it.

## What it runs, reads and sends

- **Runs** one program, `agent-presence.exe`, from its hooks. The first hook copies it to `.agent-presence` in your home folder and starts that copy in the background, without a window. The copy keeps the card up to date, and stops by itself two minutes after your last session ends, or after an hour of quiet.
- **Reads** the events Claude Code gives its hooks, and the session record on your computer to add up tokens. Only the numbers are kept. It opens that record for the session title only if you switch titles on. It also reads your Git branch, which app is in front, when you last pressed a key (never which key), and which app has the microphone open (it never hears it).
- **Sends** the card to the Discord app on your computer, and only while **Show on Discord** is on. Anyone who can see your Discord activity can read it. Prompts, replies, commands and the contents of files are never put on it. There is no telemetry.
- **Asks a model** only if you switch on **Smart summary**, which is off by default. Your last two prompts and Claude's step notes then go to Claude Haiku, through your own session and on your own Claude plan, at most once a minute. The few words it writes go on the card.
- **Loads** pictures from `cdn.jsdelivr.net`: the settings page in your browser, and Discord for the card.

The program is written in Rust. Its source and how to build it are in the [repository](https://github.com/kingslayerrq/agent-presence#build-it-yourself). It is not code-signed.

## If the card does not appear

- Check that **Show on Discord** is on and the card is not paused, with `/agent-presence:settings`.
- In Discord, check that sharing your activity is on in the settings.
- Start a new session after installing or updating the plugin.

## Help and privacy

[Report a problem](https://github.com/kingslayerrq/agent-presence/issues) · [Privacy](https://github.com/kingslayerrq/agent-presence/blob/main/PRIVACY.md) · [All settings, and removal](https://github.com/kingslayerrq/agent-presence#readme)

Not made or endorsed by Anthropic or Discord.
