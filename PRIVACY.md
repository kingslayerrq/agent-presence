# Privacy

Agent Presence runs only on your computer. Its makers receive nothing: there is no telemetry, no account and no server.

## What others can see

Nothing, until you turn on **Show on Discord** in the settings page. From then on, anyone who can see your Discord activity can read the card. The program hands it to the Discord app on your computer, and [Discord's privacy policy](https://discord.com/privacy) covers what Discord does with it.

| On by default | Off by default | Never shown |
|---|---|---|
| Agent and what it is doing | Session title | Your prompts |
| Project folder name | File name | The agent's replies |
| Model | Git branch | Commands |
| Number of subagents | Connector name | The contents of files |
| Tokens used | | |
| Timer | | |

You can switch off each detail, rename or hide a project, pause the card, or turn it off.

## What the program reads

- **Hook events.** Your agent tells the program about each step it takes. That message can hold prompts, commands and results. The hook takes out the kind of activity, the model, the project folder, the branch, the file name and the connector name, and drops the rest at once.
- **The session record on your computer**, which also holds your prompts and the agent's replies:
  - to add up tokens. Only the numbers are kept. Switch off **Tokens used** and the record is not opened for this.
  - to find the session title, only if you switch on **Session title**. The title is compared with your prompts, so that a copy of a prompt is never shown. Nothing from the prompts is kept.
- **Which app is in front, when you last pressed a key, which app has the microphone open, and whether that app is making sound.** This is how it notices typing, dictating and talking. It never learns which key you pressed, and never hears or records audio.

## What it keeps

One folder, `.agent-presence` in your home folder, with your settings and a copy of the program. It keeps no history of your sessions. Counts and timers are in memory only and are gone when the program stops.

## What it connects to

- The Discord app on your computer.
- Its own settings page, which only your computer can open.
- `cdn.jsdelivr.net`, for the pictures. The settings page loads them in your browser, and Discord loads the ones on your card.

## Delete everything

Uninstall the plugin, stop the program and delete the folder, as described under [Remove](README.md#remove).

## Questions

Open an [issue](https://github.com/kingslayerrq/agent-presence/issues). Issues are public, so leave out anything private.
