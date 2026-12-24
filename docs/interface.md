# One activity, two ways to focus

Open a project with Ctrl+Shift+O and click a file. Use Ctrl+Tab to return to your original selection and note. Hover over an icon for its name and shortcut. Drag either sidebar divider to change its width. F11 clears tabs and panels for a focused draft. Press it again to restore them.

![Projects, two tabs and an empty conversation](tabs.png)

Conversation fits beside a 320 px draft from 600 logical pixels. At 760 px both sidebars can fit. At intermediate widths the most recently requested side takes priority. In narrower windows the right toggle opens the full conversation. Shift+click extends the selection. Triple-click selects a logical line.

![Compact draft with line numbers hidden](compact.png)

Click in the sidebar composer to talk beside the draft. Ctrl+2 centers the same discussion in a reading column. Ctrl+L attaches the selection to the current note. Choosing another selection replaces its attachment. Ctrl+2 changes view without changing the attachment. The link shows the original excerpt and its current line. A removed passage keeps its excerpt. Ctrl+J returns to the pending or latest posted passage.

![The expanded conversation and composer](chat.png)

Open Menu with Ctrl+comma. Search commands, settings and posted excerpts. Use the arrow keys and Enter or click a result. Esc returns to the calling view. Ctrl+plus, Ctrl+minus and Ctrl+0 adjust or reset editing and conversation text size.

![Searchable commands with shortcuts and preference values](menu.png)

Review shows exact sample lines and marks additions and removals with signs and color. Draft history and the review record are independent. Undo reverses the applied edit and retains the decision. An imported draft has no scripted proposal.

![Review of the greeting change](review.png)

## Editor keys

Click the status bar mode or search for **keymap**. Code accepts ordinary text entry. Vim and Helix start in Normal. Try these single-selection commands on the sample.

| Action | Vim | Helix |
| --- | --- | --- |
| Move | h j k l | h j k l |
| Insert or append, return to Normal | i or a, then Esc | i or a, then Esc |
| Extend selection | v and motion | v and motion |
| Delete to next word | dw | wd |
| Delete a line | dd | xd |
| Yank a line | yy | xy |
| Paste after or before | p or P | p or P |
| Undo or redo | u or Ctrl+R | u or U |

These maps use a local register. Ctrl+C/X/V use the system clipboard. Counts, repeat, multiple selections, named registers and complete modal semantics remain open. Chat and command search always accept regular text.

## Workstation checks

- Run the [Wayland command](../README.md#run). On Linux the app requests client decorations. Check that a single title bar appears, drag the title, double-click to maximize, resize from edges and corners, and try minimize, restore and close. Check fractional scaling, dragging in both directions, a long scrolled line, blank lines, tabs and a selection spanning lines. Narrow and widen the window with an unfinished note.
- Use a real input method. Compose, cancel and commit over a selection. Check the candidate window and one-step undo. Try a combining accent, a family emoji and a supplementary-plane character. Check cross-application copy and paste. Test mixed-direction text separately.
- With a screen reader, check focus, field values, selection changes, button labels, keyboard navigation and the close confirmation. The application supplies roles and labels. Announcement quality needs verification.
- Import a disposable file, edit and press Ctrl+Q. Cancel with Esc. Press Ctrl+S, cancel the picker, then save to a fresh path. Compare original and copy. Reopen the copy in a new process. Notes are session-local.
