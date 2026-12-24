# Synweft · 0.5.0-dev

Try `env -u DISPLAY cargo run --locked -- --project . --file README.md --repo .`. The window holds a local space. Ctrl+B shows Projects. Ctrl+Alt+B toggles conversation. F11 hides tabs and panels. Git stays in a closed bottom panel until Ctrl+4. Use Ctrl+comma for commands and preferences. Click the keymap label for Code, Vim or Helix. See [the key table](docs/interface.md#editor-keys) for the subset.

Select text, press Ctrl+L and write in the sidebar. Expand the same note with Ctrl+2 or return with Esc. Post with Enter, insert a line above the excerpt and follow the reference or use Ctrl+J in conversation. Pairs of bd-editor anchors track passages through edits. Only the sample has a proposal. Review still requires an explicit decision at the exact revision.

## Ownership and limits

- src/space.rs holds inactive tabs and project navigation. src/workspace.rs owns focus and src/chrome.rs draws the window controls. Linux requests client decorations and observes the negotiated result. Menu and composer use ordinary text regardless of the editor keymap. See src/input.rs and src/surface.rs for IME and painting.
- src/settings.rs saves appearance and keymap only. Notes and histories end on close. Ctrl+S saves only a captured copy of the active draft to a new destination. Later edits stay dirty. Check every tab before discarding. See src/files.rs for the safeguards.
- Keep imports within 64 KiB and 2,048 lines while laying out every row. Project browsing considers up to 1,024 entries per directory synchronously. Use stable trusted paths. Each journal holds 256 events and replica history is limited to 8,192 operations. No live model, connected peers, recovery or in-place save.

## Evidence

The five focused activity tests and all eleven headless tests passed. The opt-in Wayland background test passed with DISPLAY unset on the workstation compositor using software Vulkan. It painted the view, checked hit testing and invoked marked text, commit and cancellation callbacks. It also checked composer routing, switching tabs and restoring an unfinished note. No desktop input was injected.

The private X11 run with --portal covered opening a project file, tabs, panel sizing, keymaps, sidebar input, clipboard, selection, shifted return, review, Git, searchable settings, narrow windows and scrolling. The mock portal exercised relative file import, cancelling close, emoji deletion and CRLF export. All documentation images are synthetic X11 captures.

Next run [the physical checks](docs/interface.md#workstation-checks). Ordinary Wayland window controls, hardware graphics, physical input methods, live dialogs, mixed-direction layout and assistive announcements need verification. Only Linux was built.
