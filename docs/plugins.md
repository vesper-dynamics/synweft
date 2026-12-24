# Compiled views

The [workspace](../src/workspace.rs) owns the active session, keyboard focus, scroll handles and optional Git status. [Space](../src/space.rs) parks inactive sessions with their viewports. Dock uses the editor renderer and the same composer as expanded Chat. Git toggles a panel without taking text input. The [registry](../src/plugins/mod.rs) binds each built-in view to a title, shortcut, hint, renderer and input handler. All five modules run in the trusted process. No external plugin loader is present.

| Change | Start here | Invariant |
| --- | --- | --- |
| Panel layout and controls | [Chrome](../src/chrome.rs) and [preferences](../src/settings.rs) | Save appearance and keymap only. Respect negotiated decorations. |
| Keyboard editing | [Keys](../src/keys.rs) and [native input](../src/input.rs) | bd-editor validates grapheme boundaries and owns undo. |
| Display, hit testing and IME geometry | [Surface](../src/surface.rs) | One set of shaped grapheme positions drives all three. |
| Find a command | [Menu](../src/plugins/menu.rs) | Search has its own selection and viewport. |
| Import or save a copy | [Files](../src/files.rs) | Write only after the picker returns a new path. Capture the revision before opening the picker. |
| Add a local note | [Chat](../src/plugins/chat.rs) | A message carries no authority to edit. |
| Decide on a proposal | [Review](../src/plugins/review.rs) | The exact snapshot must still match at acceptance. |
| Show repository state | [Git](../src/plugins/git.rs) | Only an explicit trusted root triggers a read. |
| Cross-view state | [Activity](../src/activity.rs) | Prepare the journal decision before applying the proposal. Publish only on success. |

The sample uses one replica writer. The example agent authors a proposed replacement, and the local writer applies it after approval. This exercises an anchored discussion and a review boundary. Independent peer synchronization needs separate writer identities and recovery tests. Target 1 belongs to the sample. Target 0 previews an unposted note and stays out of the journal. Posted passages start at 2. Each stores two inward-facing editor anchors and a short excerpt. The active view owns the native input handler. Composition stays outside replica history until committed. Document authority stays in bd-editor.

## Extending the workspace

Add a module and register its view, route and keyboard shortcut. Keep rendering free of repository reads, blocking requests and model calls. Test the action’s effect on the activity and on stale inputs. A plugin with a separate consumer or independent dependency set may earn its own crate.

Future third-party plugins need a versioned protocol, isolation, revocable capabilities and cancellation on unload. Rust function pointers here are private implementation details. The host must check scoped requests and protect file, repository, network and model access. A renderer may propose an action. The host must verify authority and freshness before publication.
