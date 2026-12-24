# Contributing

Start with [the project guide](AGENTS.md). Reproduce a single behavior with synthetic inputs. Retain the same activity across focus changes. Keep review bound to the exact snapshot. Only the active view handles typing. Treat plugins as trusted compiled code.

Use the pinned Rust toolchain on Linux. Run `cargo test --locked activity` from this checkout, then `./scripts/check`. Update the relevant guide and [handoff](HANDOFF.md) with observed results and limits. Check affected callers from their own checkout and refresh the integration map after committing.
