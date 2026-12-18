# beet_yoto

Yoto Make Your Own cards as a beet cli: a card directory's `card.toml` lists its tracks, `fetch` downloads their audio, and `push` uploads it to the Yoto api and creates or updates the playlist. Design and usage: `README.md`.

## Context

This repository builds on Beet, which sits beside it at `../beet`. Before working here, read `../beet/AGENTS.md` whole and the descriptions of Beet's skills, `../beet/.agents/skills/*/SKILL.md`, and follow them, and every skill that applies, as if working in Beet, as Beet's own instructions build on the global ones. This file holds only what differs here, and wins where the two conflict.

What differs from Beet's conventions:

- Depend on the `beet` facade, never the individual crates: external `#[action]`/`#[template]` macro expansions emit `beet::` paths, which only resolve against the facade. Direct bevy paths go through `beet::exports::bevy`.
- Tests use `#[beet::test]` and `beet::test_main!()`, the facade re-exports of the beet_core harness; the `test_main!` invocation is `#[cfg(test)]` gated so a plain build does not need the facade's `testing` feature.
- A downstream need alone is no reason to add to beet: upstream only what beet's existing model already wants, saying which concept it extends, in `../beet`, left unstaged there for review.
- This repo is public. Cards are personal (titles, sources, audio), so none are committed here: a card directory lives with whoever owns it, which points `BEET_WORKSPACE_ROOT` at its parent so card paths resolve there.
- The Yoto session is the `YOTO_OAUTH` user secret (beet's `UserSecretStore`), never a file in the repo. Never print it.

## Commands

- `just cli login`: sign in through the browser, needs a terminal
- `just cli fetch <card-dir>` / `just cli push <card-dir>`: download track audio, then upload and create or update the playlist
- `just cli icons [<query>]`: search the public icons by title or tag
- `just test`: the native suite
- `just fmt`: the pinned nightly format, never `cargo fmt`
