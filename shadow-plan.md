# Plan: shadow and rounded corners for WordCraft on KDE

Written overnight from reading the code. Nothing was changed, pushed or posted.

## The short version

- The shared shadow work (winit#74, egui#129 and your craft-libs `claude/frame-corners` branch) is built for **an app with one main window**, like PdfCraft.
- **WordCraft on Wayland works differently:** its main window is hidden, and every document opens in its own window. So the shared code as it is would put the shadow on a window nobody sees, and WordCraft would get none.
- **The fix is small and goes in your craft-libs branch, before it becomes a PR:** remember a shadow per window instead of one for the whole app. Then WordCraft adds about 20 lines to attach a shadow to each document window.
- **The shadow only exists on native Wayland.** WordCraft on KDE starts on X11 (XWayland) by default, and there it stays flat, with square corners and no shadow. To get the shadow by default, WordCraft also needs to start on Wayland: storytold/wordcraft#5553 does that.

## What the shared work does today

From `crates/window/src/shadow.rs` and `crates/ui-shell/src/shell/embed.rs` on `claude/frame-corners`:

1. **`attach_frame_shadow(ctx, window)`**, called once with the main window. It asks winit for a see-through strip around the window (winit#74). On anything but Wayland it does nothing.
2. **`frame_shadow_input(ctx, raw)`**, called every frame from `App::raw_input_hook`. It shrinks the area the app lays out into, so the UI sits inside the strip.
3. **Painting, automatic.** Each frame the shared code tells the renderer to round the corners and draw the theme's shadow in the strip (egui#129), and draws a thin outline. A press in the strip resizes the window.
4. **The app makes the window see-through** (`shadow::transparent`) and sets a fully transparent background colour.

## Why that doesn't fit WordCraft yet

- **One shadow per app.** The attached shadow is stored once for the whole app (`ctx.data`, under one fixed id). The "corners and shadow" message to the renderer is also remembered once. With several document windows, they would all share one strip size and step on each other.
- **The wrong window.** On Wayland, WordCraft's main window has no window on screen at all (the "windowless root", `main.rs`, ADR 0001). Its documents are separate windows. So there's no main window to attach to.
- **The input hook doesn't reach documents.** `App::raw_input_hook` only runs for the main window, not for document windows (`main.rs` says so, and so does egui's own `viewport_hooks.rs`).

The good news: the egui version WordCraft uses already has hooks for every window, documents included:

- `ViewportHooks::window_attached` hands over each window as it opens. WordCraft already uses it for file dialogs.
- `ViewportHooks::raw_input` runs for every window's input. WordCraft already uses it for file drops.

The shared window settings also already have a "see-through" switch (`WindowSpec::transparent`).

## Proposed changes

### 1. craft-libs, on your `claude/frame-corners` branch, before it becomes a PR

- Store the attached shadow **per window** (keyed by viewport id), not once for the app.
- Remember the "corners and shadow" message **per window** too.
- `frame_shadow_input` and painting work on the window currently being drawn.
- Keep the current one-window calls working, so PdfCraft's planned change still works as it is.
- A test: two windows with different strip sizes don't affect each other.

This is a change to your own unmerged branch, so no extra PR. It also keeps the shared code ready for other apps with several windows.

### 2. WordCraft, a small PR after craft-libs merges

- Turn on the shared shadow feature (`ui-frame-shadow` / `window-shadow` in `apps/wordcraft/Cargo.toml`).
- Make document windows see-through, only where the app draws its own title bar.
- In `ChildWindows::window_attached` (`main.rs`), attach a shadow to each document window, and forget it when the window closes.
- In `ChildWindows::raw_input`, call the per-window input step.
- A transparent background colour, so the strip shows the desktop.

Per the project rules this waits for its own PR that moves WordCraft to the new craft-libs version.

### 3. Getting it by default on KDE

- WordCraft picks X11 when it can, because of an old reason (no file drops on Wayland) that no longer holds. storytold/wordcraft#5553 switches KDE to native Wayland by default, and also fixes resize flicker. Until that merges, you can choose Wayland in File > Options > Advanced > Linux display server, or start with `WORDCRAFT_WAYLAND=1`.
- On X11, the app-drawn window stays square and flat. That's also true of PdfCraft. A shadow on X11 would need different work (an X11 compositor property), which is out of scope.

## Order

1. winit#74 and egui#129 merge (waiting for review).
2. Your craft-libs branch gets the per-window change (step 1 above), then becomes a PR and merges.
3. WordCraft moves to that craft-libs version (its own PR).
4. The WordCraft shadow PR (step 2), tested on your laptop first.
5. Separately: #8199 (title bar) and #5553 (Wayland by default) need to merge for this to show up without settings.

Step 2 of this list is for the chat that owns `claude/frame-corners`. It doesn't depend on anything else merging. The WordCraft changes in "2. WordCraft" can then be tried in a test build pointing at the forks, as was done for the drag fix (storytold/craft-libs#9776), before any PR.

## Things I haven't checked

- Whether the egui#129 "corners and shadow" renderer change works for a document window as well as for the main window. It's sent per window, so it should, but I haven't run it.
- How KDE draws the strip for windows of the same app that overlap.
- Dialogs: WordCraft's dialogs are their own windows too. This plan leaves them flat, as today.
