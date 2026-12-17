# Firefox window grouping

This branch applies [PR #3508](https://github.com/niri-wm/niri/pull/3508) to Niri v26.04.

From a Wayland desktop with Firefox on PATH, run `nix build` if you do not already have a result link, then run `./test-firefox`. The launcher starts a nested compositor with a fresh Firefox profile under XDG_RUNTIME_DIR, which normally clears at logout. It leaves the host configuration alone.

Use Ctrl+N to open another Firefox window. The segments on the left represent windows in the same column. The patch does not add text labels.

| Nested shortcut | Action |
| --- | --- |
| Alt+J / Alt+K | Move down or up within the stack, crossing into adjacent workspaces at the ends |
| Alt+Ctrl+] | Expel a window to the right |
| Alt+Ctrl+[ | Rejoin the column to the left from a single-window column |
| Alt+H / Alt+L | Focus another column |
| Alt+Ctrl+T | Toggle tabbed display |
| Alt+Shift+Escape | Quit the nested compositor |

See `resources/firefox-tabs.kdl` for the Firefox rule. Stock Niri 26.04 rejects `open-consume-into-column`.
