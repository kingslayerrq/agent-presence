---
name: settings
description: Open the Agent Presence settings page, where the person chooses what their Discord card shows, pauses it, or switches it on or off. Use only when they ask for these settings.
---

Run this in PowerShell, then tell the person in one short sentence that the settings page is open in their browser:

```powershell
& "$HOME\.agent-presence\bin\agent-presence.exe" settings
```

If the file does not exist, the plugin's hooks have not run yet. Ask the person to allow them in Settings > Hooks and to send one message first.
