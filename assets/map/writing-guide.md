Write the grand map of this project in `docs/GRAND_MAP.md`. Gary turns that file into a visual map: a picture of how the parts connect, a feature map, and the design choices behind it.

## Who reads it

A developer who has never opened this code, reading over coffee. They should finish knowing what the project does, how it is put together, what it can do today, and why it was built this way.

- Use everyday words and full sentences. If a technical term is unavoidable, explain it in the same sentence.
- Name parts by the job they do ("Task desk", "Notebook"), not by folder or class name. Paths belong only on the `Files:` line.
- Say what a thing does for people before saying how it works.
- Keep each description to one to three short sentences.
- Read the code and existing docs before you write. Never describe something that is not there. Mark ideas as `planned`.

## Size

Aim for 5 to 10 parts, 5 to 15 features and 3 to 8 design choices. Group small things together. Leave out tests, build scripts and generated files unless they matter to the story.

## Format

Keep these headings and labels exactly, because Gary reads them. Everything else is free text.

```markdown
# <Project name>

<What this is, who it is for and what it does for them, in two or three sentences.>

## How it works

1. **<Step name>**: <What happens, from the user's point of view.>
2. **<Step name>**: <What happens next.>

## Blueprint

### <Part name>

<What this part takes care of.>

- Files: <folder or file>, <folder or file>
- Connects to: <Other part name> (<what it needs it for>), <Other part name> (<why>)

## Features

### <Feature name>

<What someone can do with it, and why they would want to.>

- Status: working
- Uses: <Part name>, <Part name>

## Design

### <The choice, as a short statement>

<Why this was chosen.>

- Instead of: <what was not chosen>
- Trade-off: <what it costs>
```

- `Status` is `working`, `building` or `planned`.
- `Connects to` points from a part to the parts it relies on. Use the exact part names from your own headings.
- Add `- Tasks: T001, T002` to a feature when Gary tasks are building it. The map then shows live progress.
- `Instead of` and `Trade-off` are optional.

If `docs/GRAND_MAP.md` already exists, update it. Keep wording that is still true.

When you are done, run `gary map --no-open` and fix anything it lists under "Worth checking".
