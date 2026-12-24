# Claude Code · Delta X Software Pro

The shared project rules apply to every session. Keep them in one place.

@AGENTS.md

## Start here

1. Reply in Vietnamese. Read the [current handoff](docs/handoff.md) first.
   Check the checkout before describing what shipped or starting work.
   Local code and published installers can carry the same version number.

   ```sh
   git status -sb
   git log -5 --oneline --decorate
   git log --oneline origin/main..HEAD
   git diff --cached --stat
   ```

2. Read [architecture](ARCHITECTURE.md), [product scope](docs/product-brief.md)
   and [roadmap status](docs/roadmap.md#status) before editing. Follow the
   owner's current request. Open checks in the handoff grant no permission
   to start a stage, operate hardware or publish.
3. Use the [module map](docs/engineering/modules.md) and [decisions](docs/engineering/decisions.md)
   to trace a change through the existing UI, API, core and simulator.
   Follow [Contributing](CONTRIBUTING.md) for review and [setup](docs/engineering/setup.md)
   for offline checks. Read [release instructions](docs/release.md) before a release.

## Work and verify

- Start with the [Elbot lab](docs/engineering/elbot-lab.md) or the relevant
  simulator test in the handoff. Use the built-in browser pane for the Vite
  mock and plugin stand-ins. Inspect `.claude/launch.json` before choosing a
  configuration. A Remote browser or the owner's MCP session can reach real
  devices. Use the [isolation instructions](docs/handoff.md#how-things-were-checked-and-the-traps)
  before starting a separate core. Esc always requests STOP.
- Preserve unrelated edits, untracked files and existing staged work. Stage
  only intended paths. Commit locally with the required body and assistant
  credit. Ask before pushing, tagging or publishing.
- Report the commit, checks run, failures or skips, and what still needs the
  owner. Distinguish mock UI, real core with simulators, packaged builds and
  physical trials. When updating the handoff, date the snapshot and keep
  version-specific facts there so this entry point stays useful.
