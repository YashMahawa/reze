# The Reze skill

It teaches an AI agent to write clear Markdown notes, draw clean diagrams, charts and step cards, make Reze themes, and work with notes open in Reze. It is useful for any Markdown; the app is only needed for the parts that open or render notes.

## Install

For Claude Code, Codex, Cursor, Gemini CLI and other agents that read skills (needs Node.js 22.20 or newer):

```sh
npx skills add https://github.com/YashMahawa/reze
```

Add `-g` to install it for every project, or `-a claude-code` to pick an agent.

In Claude Code, as a plugin:

```text
/plugin marketplace add YashMahawa/reze
/plugin install reze@reze
```

With Reze installed, and no Node.js or network:

```sh
reze agent install-skill --agent claude
```

`--agent` takes `claude`, `codex`, `cursor`, `gemini` or `agents`, and `--destination FOLDER` puts it elsewhere. `--replace` updates a copy that is already there, backs up the old one and keeps `references/local-preferences.md`. **Settings → AI agents** in the app does the same.

By hand: export the skill `.zip` from that page, or copy the whole `reze` folder from here, into your agent's skills folder. Keep `SKILL.md`, `references/` and `assets/` together. Start a new session if the agent does not see the skill.

Older versions of Reze called this skill `super-md`. Reze updates a copy in that folder where it is. If you install with one of the other commands, delete the old `super-md` folder so that the agent does not load both.

## Your own defaults

Put personal preferences in `references/local-preferences.md` inside your installed copy. Do not share that file, or the app's private MCP setup guide. The skill itself contains no keys, links or personal details.
