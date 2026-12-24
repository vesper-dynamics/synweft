# Working on Synweft

Compose one activity from editing, conversation, review and Git views.

Read [the checkpoint](HANDOFF.md) and check `git status -sb` and recent commits. Preserve unrelated work. Start at [the owner](src/workspace.rs) and [the focused check](src/activity.rs). Run `cargo test --locked activity`.

Retain the same activity across focus changes. Keep review bound to the exact snapshot. Only the active view handles typing. Treat plugins as trusted compiled code.

Use a module ownership header, document public contracts and follow Rustfmt. Test synthetic inputs and the affected consumer. Run `./scripts/check`, review staged changes and use `Agent:` and `Requested-by:` trailers. Keep commits local unless publication is authorized.
