# Privacy

Agent Presence runs only on your computer. Its makers receive nothing: there is no telemetry, no account and no server.

## What others can see

Nothing, until you turn on **Show on Discord** in the settings page. From then on, anyone who can see your Discord activity can read the card. The program hands it to the Discord app on your computer, and [Discord's privacy policy](https://discord.com/privacy) covers what Discord does with it.

| On by default | Off by default | Never shown |
|---|---|---|
| Agent and what it is doing | Session title | Your prompts, word for word |
| Project folder name | File name | The agent's replies |
| Model | Git branch | Commands |
| Number of subagents | Connector name | The contents of files |
| Tokens used | Smart summary of the task | |
| Timer | A button with a link to this project | |

You can switch off each detail, rename or hide a project, pause the card, or turn it off.

## What the program reads

- **Hook events.** Your agent tells the program about each step it takes. That message can hold prompts, commands and results. The hook takes out the kind of activity, the model, the project folder, the branch, the file name and the connector name, and drops the rest at once.
- **The session record on your computer**, which also holds your prompts and the agent's replies:
  - to add up tokens. Only the numbers are kept. Switch off **Tokens used** and the record is not opened for this.
  - to find the session title, only if you switch on **Session title**. The title is compared with your prompts, so that a copy of a prompt is never shown. Nothing from the prompts is kept.
- **Which app is in front, when you last pressed a key, which app has the microphone open, and whether that app is making sound.** This is how it notices typing, dictating and talking. It never learns which key you pressed, and never hears or records audio.

## Smart summary

This is off until you switch it on, and it is much more likely than anything else here to reveal what you asked for. While it is on:

- A part of the plugin that runs inside Claude Code keeps your last two prompts and Claude's last eight step notes in memory. They are not saved and not given to the program.
- At most once a minute it sends them to Claude Haiku, through the Claude Code session you are already in and on your own Claude plan. That is the same company and account your prompts already go to.
- The line that comes back is checked: three to ten plain words and an emoji or two, with no digits, links or file names. Then it goes on the card, where anyone who can see your Discord activity can read it.
- The model is told to leave out names and anything private. That usually works, but nobody can promise it. "Drafting a message to a healthcare provider" names nobody and still says a lot.

Nothing is read or sent for a project that you rename, hide or exclude, while the card is paused, or while **Show on Discord** is off.

## What it keeps

One folder, `.agent-presence` in your home folder, with your settings and a copy of the program. It keeps no history of your sessions. Counts and timers are in memory only and are gone when the program stops.

## What it connects to

- The Discord app on your computer.
- Its own settings page, which only your computer can open.
- Claude, only for the smart summary, and only through your own Claude Code session.
- `cdn.jsdelivr.net`, for the pictures. The settings page loads them in your browser, and Discord loads the ones on your card.

## Delete everything

Uninstall the plugin, stop the program and delete the folder, as described under [Remove](README.md#remove).

## Questions

Open an [issue](https://github.com/kingslayerrq/agent-presence/issues). Issues are public, so leave out anything private.
