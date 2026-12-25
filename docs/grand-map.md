# Grand Map

The grand map shows a whole project on one page, for people rather than for AI agents:

- **Overview:** what the project is and how it works, step by step.
- **Blueprint:** the parts of the project, with arrows from each part to the parts it relies on. Pick a part to see what it does, why it is connected and which features need it.
- **Features:** what the project can do, whether each feature is working, being built or planned, and which parts make it work.
- **Design:** the choices that shape the project, why they were made and what they cost.

Gary's own map is in [GRAND_MAP.md](GRAND_MAP.md).

## See it

```sh
gary map
```

This saves one HTML file and opens it in your browser. The file works offline, so you can send it to someone who does not use Gary (`gary map --out map.html`). In the Desktop App, open **Map**.

## Get one written

Without any setup, Gary draws a rough draft from your code. Its names are folder names, so it is only a starting point. To get a map in everyday words:

1. Run `gary map --prompt --copy`, or click **Copy the prompt for your AI** on the map.
2. Paste it into your AI assistant. It reads the project and writes `docs/GRAND_MAP.md`.
3. Read it, change what you like and commit it. It is a normal Markdown file that also reads well on GitHub.

If you use the `gary-brainstorm` skill, you can simply ask it for a grand map.

## Keep it true

- Task progress is live. Add `- Tasks: T001, T002` to a feature and the map shows how many are done. Active plans that no feature mentions appear on their own.
- When the map no longer matches the project, for example because a folder moved or a new one is missing, it lists that under **worth checking**, and `gary map` prints it.
- When a plan changes what the project can do, `gary-mastermind` adds a last small task to refresh the map. You review it like any other change.

The full format is in [`assets/map/writing-guide.md`](../assets/map/writing-guide.md).
