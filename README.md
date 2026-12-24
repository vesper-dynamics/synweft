# Synweft

A native, GPU-accelerated Linux workspace uniting **plain text, Markdown, Git, and AI collaboration** in one continuous environment.

**Status:** `0.5.0-dev` · Linux (Wayland & X11) · Built with Rust & GPUI

Synweft is designed around a single principle: **whatever you are focused on belongs in the center, while conversation and tools live quietly at the periphery—and expanding a conversation never breaks context.** Ordinary editing, linked Markdown preview, Git inspection, and local notes work completely offline.

## Highlights

- **Editor Focus & Conversation Focus with smooth morphing:** Switch seamlessly between editing (with a compact right-hand assistant) and a full 3-column conversation workspace (`Editor` | `Chat` in the titlebar, `Ctrl+1` / `Ctrl+2`, or **Expand conversation** / **← Return to editor**). Both views share the exact same live conversation, unsent draft, and anchored references.
- **Bidirectional position-linked Markdown preview:** Toggle split source + rendered preview with **`Ctrl+Shift+M`** or the preview icon. Scrolling either pane moves the other in lockstep by document block position, and clicking any rendered block jumps the editor caret directly to its source line.
- **Anchored passage discussion & review:** Select any passage, press **`Ctrl+L`**, and attach a note. Anchors track text across edits via `bd-editor` CRDTs. Proposals require explicit approval on the exact revision and expire if the draft changes.
- **Local activity persistence & revolving context:** Conversations, anchored passages, and CRDT revolving context windows (`bd-collaboration`) persist locally under `$XDG_DATA_HOME/synweft/store`.
- **Git inspection:** Inspect an explicit trusted worktree via `bd-git` (`gitoxide`) with `--repo`.
- **Modal keymaps:** Switch between **Code**, **Vim**, and **Helix** document bindings.

## Quick start

Keep `bd-collaboration`, `bd-editor`, `bd-search`, `bd-git`, `bd-gui`, and `bd-theme` alongside this checkout. Requires Rust 1.100.1 and a Linux desktop with GPUI-compatible graphics drivers (Wayland or X11).

```sh
# Launch the built-in sample with a scripted review proposal
cargo run --locked

# Open a local project, Markdown file, and Git worktree
cargo run --locked -- --project . --file README.md --repo .
```

To force a specific display backend:
- **Wayland:** `env -u DISPLAY cargo run --locked`
- **X11:** `env -u WAYLAND_DISPLAY cargo run --locked`

## Shortcuts

| Action | Shortcut |
| --- | --- |
| Focus Editor / Expand Conversation | `Ctrl+1` / `Ctrl+2` |
| Toggle split Markdown preview | `Ctrl+Shift+M` |
| Discuss selected passage | `Ctrl+L` |
| Jump to anchored passage (in Chat) | `Ctrl+J` |
| Toggle Workspace / Assistant panel | `Ctrl+B` / `Ctrl+Alt+B` |
| Review proposal / Toggle Git panel | `Ctrl+3` / `Ctrl+4` |
| Command & settings palette | `Ctrl+,` |
| Focus mode (hide chrome & panels) | `F11` |
| Open file / Open project folder | `Ctrl+O` / `Ctrl+Shift+O` |
| Switch / Close tab | `Ctrl+Tab` / `Ctrl+W` |
| Save a new copy | `Ctrl+S` |

## Adding intelligence & contributing

Synweft intentionally ships offline-first with clean boundaries so contributors can plug in intelligence without rebuilding the editor or workspace shell:

- **Model & agent backends:** Wire local loopback or external providers through `bd-provider`, `bd-context`, and `bd-agent` into the right-hand **Agent** settings panel (`Model`, `Context`, `Tools`, `Permission`, `Voice`).
- **Voice:** The composer mic button already captures an anchored selection snapshot at trigger time; speech-to-text and voice streaming can attach directly to that hook.
- **Persistence & collaboration:** Extend `bd-collaboration`'s CRDT `ContextWindow` and `Store` for cross-session search, multi-peer sync, or richer causal timelines.

## Verify

```sh
./scripts/check
```

Optional compositor smoke tests:
- Wayland background layer test: `env -u DISPLAY cargo test --locked --lib wayland_background -- --ignored`
- Private X11 window test: `python3 scripts/window-test.py --capture /tmp/synweft-frames`

See [CONTRIBUTING.md](CONTRIBUTING.md), [SECURITY.md](SECURITY.md), and [ROADMAP.md](ROADMAP.md).
