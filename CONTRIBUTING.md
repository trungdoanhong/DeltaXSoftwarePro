# Contributing to Delta X Software Pro

Start with a simulator. The owner runs all physical tests. Nothing in the
onboarding exercise requires a robot, camera, phone, signed build or user project.

## Your first change

| When | Work | Evidence to share |
| --- | --- | --- |
| Day 1 | Read [project rules](AGENTS.md), then [set up a clean checkout](docs/engineering/setup.md). | Commit ID, platform and versions, green Elbot checks. |
| Day 2 | Follow a request using the [module map](docs/engineering/modules.md). Read the [engineering decisions](docs/engineering/decisions.md). | Identify the state owner, public interface, simulator and tests for the change. |
| First review | Complete the [Elbot lab](docs/engineering/elbot-lab.md). | A small local diff, failing then passing test, UI evidence and untested areas. |

Use the [handoff](docs/handoff.md) for current exceptions and the [roadmap status](docs/roadmap.md#status)
for scope. Check the [changelog](CHANGELOG.md) before attributing a feature to a release.
The [product brief](docs/product-brief.md) and [hardware checklist](docs/hardware-checklist.md)
are in Vietnamese. The [user guide](docs/user-guide.md) covers operation.

## Working agreement

1. Agree on a problem and an observable acceptance check with the relevant
   [module reviewer](docs/engineering/modules.md). The owner chooses when a new
   roadmap stage starts. Capture the current behaviour before refactoring.
2. Start from an agreed commit in a clean checkout. Check `git status -sb` and
   `git rev-parse HEAD`. Use a short branch such as `feat/vision-board-label`,
   `fix/elbot-preview` or `codex/vision-review` for Codex. Keep unrelated changes out.
3. For a shared command, agree on arguments, return data, errors and access
   before editing. Update both ends, mocks, tests and its row in the
   [table of rights](crates/deltax-core/src/policy.rs) together. Use the [decision log](docs/engineering/decisions.md) for a change
   that alters an invariant. Preserve old project files and plugin compatibility.
4. Use English for code, comments and technical docs. Localize UI text in both
   dictionaries with identical key order, and with the words of the
   [glossary](src/i18n/glossary.ts). Use the existing design tokens and the
   shared [controls](src/components/).
   Run Rust formatting on touched code. Never run Prettier across this repository.
5. Review `git diff`, stage intended files by path and inspect `git diff --cached --check`
   and `git diff --cached`. Use a conventional subject such as
   `fix(vision): clear stale measurements on size changes`. Explain why in the
   body. Credit any writing assistant in a `Co-Authored-By` trailer.
6. Commit locally. Obtain the owner's permission before pushing a branch,
   tagging or publishing. When authorized, open a draft PR into the agreed base
   and fill in the [review template](.github/pull_request_template.md). Never
   include credentials, private recordings, user projects or machine paths.

## Review and integration

- [CODEOWNERS](.github/CODEOWNERS) routes review to the repository owner.
  The module map identifies additional expertise. The maintainer assigns a
  human reviewer familiar with the changed area. A role name is not a GitHub
  account. Add actual delegates only after their access is confirmed.
- Reviewers should follow the change from input to effect. For motion, device
  access, permissions, persistence, remote or plugin changes, check the refusal
  path and the recovery path as well as success. Record what happens on STOP,
  disconnect, stale input and partial failure where relevant.
- Run `npm run check` ([what it covers](docs/engineering/setup.md#full-local-checks)) and inspect
  the [CI matrix](.github/workflows/ci.yml). Require evidence for the affected
  platforms and resolve failures before merging. These are team practices.
  Repository branch protection is managed separately.
- A maintainer reviews the final diff, removes experiment-only changes and
  records any hardware gap with the owner in the [checklist](docs/hardware-checklist.md).
  Keep simulation-only features labelled. Update the roadmap status for a
  completed stage and `[Unreleased]` for user-visible changes.
- After integration, verify the merged revision. If a regression escapes,
  isolate the first bad revision, add a reproducer and prepare a reviewed
  revert or correction. Keep shared history intact. Follow the
  [release runbook](docs/release.md) for the separate release decision.
