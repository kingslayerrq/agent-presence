# Agent Presence

Shows what your coding agent is doing on your Discord profile. Works with **Claude Code**, in the terminal and in the desktop app. Windows only for now.

![An example card: Claude Code, Editing in my-project, 2 subagents, Opus 5.6, 48k tokens](docs/card.png)

It is a plugin, so there is no app to install or keep open. The first thing your agent does starts a small hidden helper, which leaves when you stop working.

## Install

```
/plugin marketplace add kingslayerrq/agent-presence
/plugin install agent-presence@agent-presence
```

Then start a new session.

**Switch it on.** Nothing reaches Discord until you do. A settings page opens in your browser the first time your agent runs: turn on **Show on Discord**. The Discord desktop app must be running, with activity sharing on.

## What it shows

One session at a time: the one you are using. By default the card has the agent, what it is doing, the project folder, the model, how many subagents are working, the tokens used, and a timer.

It tells 28 things apart, such as thinking, editing, running tests, searching the web, directing subagents, and waiting for your permission. It also notices when you are typing, dictating or talking to the agent.

Open the settings with `/agent-presence:settings`. There you can:

- switch each detail on or off, including session title, file name, git branch and connector name, which are off by default
- reword or switch off every message, and change the pictures
- rename a project, hide its details, or never show it
- let your sessions take turns on the card
- add a button that leads other people to this plugin (off by default)
- switch on **Smart summary**, which describes the whole task instead of each step, with an emoji that suits it: "🔐 Fixing the login page"
- pause the card

## Privacy

Anyone who can see your Discord activity can read the card.

- **Never on the card, and never given to the program:** your prompts, the agent's replies, commands, and the contents of files. The hook drops them before anything else sees the event.
- **Smart summary is off by default, because it is much more likely to reveal what you asked for.** While it is on, your last two prompts and Claude's short notes on its steps go to Claude Haiku, through the Claude Code session you are already in. It writes a few words, and those go on the card. It is told to leave out names and anything private, and lines with digits, links or file names are dropped, but it can still give away what you are working on. Projects that you rename, hide or exclude are left out.
- **Typing** is noticed from the time of your last key press, never which key. **Dictating and talking** are noticed from which app has the microphone open. No audio is heard or recorded.
- **Token counts** come from the session records your agent keeps on your computer. Those also hold your prompts, so only the numbers are kept. Switch off "Tokens used" and the records are not opened for counting.
- **Session titles** come from the same records, which are opened for them only if you switch titles on. A title often repeats what you asked, so think before you do.
- There is no telemetry. The program talks only to the Discord app on your computer. The card's pictures are web links, which Discord loads, and so does the settings page.

More in [PRIVACY.md](PRIVACY.md).

## Known limits

- Smart summary needs a Claude plan and Claude Code 2.1.287 or later. It uses a little of your plan, at most one short request a minute, and stops at 90% of any limit. With an API key it stays off, so it never costs extra.
- When you approve a permission, no hook says so. The card shows "Reviewing a permission" until that tool finishes.
- Typing in an ordinary chat in the same app counts for the coding session you prompted last.
- Dictating and talking have not been confirmed in the real apps yet.

## Remove

```
claude plugin uninstall agent-presence@agent-presence
```

Then stop the helper and delete what it kept, in PowerShell:

```powershell
& "$HOME\.agent-presence\bin\agent-presence.exe" quit
Remove-Item -Recurse "$HOME\.agent-presence"
```

## Build it yourself

The plugin carries its program in `plugin/program`, because Claude Code installs plugins straight from the repository. It is not code-signed. To build your own, with Rust 1.101 or newer:

```
cargo test --workspace
cargo build --release -p agent-presence
claude plugin test plugin
node crates/presence/tests/whole.mjs target/release/agent-presence.exe
```

Then copy the program to `plugin/program`. The last command runs everything against a pretend Discord and needs Node and `chrome-headless-shell`; the top of the file says how to get it. [docs/design.md](docs/design.md) explains how it works.

## Credits

Emoji pictures are from [Twemoji](https://github.com/twitter/twemoji), © Twitter and contributors, under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). The agent pictures are our own drawings.

This project is not made or endorsed by Anthropic, GitHub, Cursor, xAI, Meta or Discord. Their names belong to them and are used only to say which agent is running.

The code is under the [MIT licence](LICENSE).
