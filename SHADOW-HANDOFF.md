# Handoff: window shadow and rounded corners (and the personal build)

Written on 2026-12-18 by the chat that did this work, for the PdfCraft chat that takes it over. Nothing here
needs redoing: everything below is pushed, and the two upstream PRs are open and in review.

## 1. What this is, in one paragraph

On Linux Wayland (KDE Plasma, Cinnamon and others), a Craft app with its own title bar (PdfCraft's default)
draws a window without decorations, so the compositor gives it no shadow and leaves its corners square: a flat
rectangle next to the other windows. The fix has three layers, each in its own repo: **winit** lets the app keep a
strip around its window that the compositor treats as shadow, not window; **egui**'s renderers round the window's
corners and draw the shadow behind the window; **craft-libs** connects both to the theme (shadow size, outline,
corner radius) for every Craft app. Then each app turns it on with a few lines. The user tested every layer on
their KDE Plasma laptop through a craft-libs example (see section 6) and was happy with the look.

## 2. The user (read this first)

- Explain things in **plain words**, short, no jargon, no nicknames for things. When unsure what they mean, ask.
- **Tell the plan before coding** anything non-trivial, and wait for a yes.
- **Nothing goes upstream before they've tested it.** No draft PRs ("if it's not ready, don't open it").
- They open PRs and post replies themselves, from links and text you give them (see section 8 for why).
- **American English**, and **no em dashes** in anything you write for them.
- They're on Ubuntu 26.04, **KDE Plasma 6, Wayland**, AMD Ryzen 7 7730U laptop (8 cores / 16 threads), Central
  Time. Building PdfCraft in release mode on the laptop makes it unusable (memory), so: small examples on the
  laptop, full builds on GitHub Actions (section 7) or in the cloud.
- They prefer PdfCraft's own title bar over KDE's ("Use system title bar" off).
- They work with three chats: this PdfCraft chat (after the handoff, the only PdfCraft one), a **WordCraft chat**
  (WordCraft's own title bar; it opened storytold/craft-libs#9776 and wrote the plan in section 5), and before, a
  second PdfCraft chat. Each chat owns its area; personal builds come from one place only.

## 3. Upstream PRs (open, in review)

### storytold/winit#74: "Wayland: let a window that draws its own frame keep a band for its shadow"

- https://github.com/storytold/winit/pull/74
- Base `craft/0.30.13` (the branch the Craft apps use; NOT `master`, which is winit 0.31 work).
- Head: `addition-official/winit`, branch `claude/wayland-client-inset`, commits `08cb1e5` (the feature) and
  `294de74` (review fixes).
- API: `WindowExtWayland::set_client_inset(inset)` and `client_inset()`. The window geometry
  (`xdg_surface.set_window_geometry`) sits `inset` logical px inside the surface; configured sizes get the band
  added back (`with_band`), so `inner_size` includes the band; size limits and suggested bounds exclude it
  (`without_band`); the band is 0 while maximized, fullscreen or tiled, or while winit's own frame shows. X11
  ignores it. Code: `src/platform/wayland.rs`, `src/platform_impl/linux/wayland/window/{mod.rs,state.rs}`,
  changelog in `src/changelog/unreleased.md`.
- Review: FredApps (Collaborator) requested changes on Dec 18: clamp the inset for origin and extent on small
  surfaces, checked arithmetic, handle min/max sizes, add tests. All done in `294de74`; the user posted a reply
  and re-requested review. **The CI failure "Test nightly Android › Check documentation" is not ours:** with
  `rustc 1.102.0-nightly (2026-12-17)`, `cargo doc --target aarch64-linux-android --features
  android-native-activity` fails identically on the base `7d7bad8` (`jni 0.22.5`, E0478/E0311). The reply says so.
- After each push, a maintainer has to approve CI again (outside contributor).
- Checks to run before pushing here: `cargo test --lib`, `cargo clippy --all-features --all-targets -- -D
  warnings`, and with `--no-default-features --features wayland,wayland-dlopen` and `--features x11`. Format only
  the files you touched with `rustfmt --edition 2021 <files>`: the repo's rustfmt.toml needs nightly, and
  `cargo fmt` on stable reformats unrelated files.

### storytold/egui#129: "egui, eframe, egui-wgpu, egui_glow: a window that draws its own frame gets rounded corners and a shadow"

- https://github.com/storytold/egui/pull/129
- Base `next` (the branch the Craft apps use; NOT `main`). Based on `c07cebd`.
- Head: `addition-official/egui`, branch `claude/window-corner-radius`, commits `d28d61b` (the feature) and
  `c75beb3` (review fixes).
- API: `ViewportCommand::WindowFrame(Option<WindowFrame { rect, corner_radius, shadow }>)`. After the window's
  content, the renderer (1) makes the pixels in the rectangle's corners outside the rounded ones transparent
  (blend Zero/SrcAlpha with an anti-aliased coverage), then (2) draws the shadow BEHIND the window (blend
  OneMinusDstAlpha/One, "destination over"), so it shows only where the window is transparent: the band and the
  corner wedges. The shadow geometry is `WindowFrame::shadow_fade()` (matches `Shadow::as_shape` as the
  tessellator feathers it), shared by both renderers. eframe keeps the last frame per viewport (like
  `Transparent`) and hands it to `egui_wgpu::winit::Painter::set_viewport_frame` /
  `egui_glow::Painter::paint_window_frame`. Files: `crates/egui/src/viewport.rs` (+ `lib.rs` export),
  `crates/egui-winit/src/lib.rs` (no-op arm), `crates/egui-wgpu/src/{window_frame.rs,window_frame.wgsl,winit.rs,lib.rs}`,
  `crates/egui_glow/src/{window_frame.rs,painter.rs,lib.rs}`, `crates/eframe/src/native/{wgpu,glow}_integration.rs`.
- **Why the shadow is in the renderer and not painted by egui (don't undo this):** the first version painted the
  shadow with egui and clipped the corners at the end; the clip also wiped the shadow under the corner wedges, so
  the user saw a notch of desktop at each corner. Drawing the shadow behind the window after the clip is the only
  correct order.
- Review: FredApps requested changes on Dec 18: an immediate viewport's `LastPaint` didn't include the frame, so a
  frame change could be skipped. Fixed in `c75beb3` (frame in `LastPaint`, plus a repaint request when the frame
  changes, in both integrations, because commands are applied after the pass is painted), and "color" -> "color"
  (their typos check). User replied and re-requested review. **The CI failure "Format + check › Lint vertical
  spacing" is not ours:** `scripts/lint.py` reports the same 2 findings on `next` itself
  (`crates/egui/src/widgets/button.rs` lines 36 and 38). The "PR Branch Name Check" startup failure is a repo
  Actions policy (`pull_request_target`), not us.
- Checks run before pushing: `cargo fmt --all --check`, `python3 scripts/lint.py` (expect only the 2 button.rs
  findings), `typos` (pip package), clippy `--all-targets --all-features -D warnings` on egui, egui-winit,
  egui-wgpu, egui_glow; eframe clippy with `--no-default-features --features
  glow,wgpu,wayland,x11,default_fonts,accesskit,persistence`, and `--features x11` / `x11,wgpu_no_default_features`;
  wasm32 clippy of eframe (`wgpu,persistence`) and `egui_demo_app` (`--all-features`); `RUSTDOCFLAGS=-D warnings
  cargo doc --no-deps --all-features` (and `--document-private-items`); tests: `cargo test -p eframe --lib`
  (68 pass) and the new ones. Shaders: WGSL validated with naga 30, the GLSL with `glslangValidator` as GLSL 1.40,
  3.30, ES 1.00 and ES 3.00 (build each with `#version ...` + `#define NEW_SHADER_INTERFACE 0/1`).
- The user tested it on KDE with both renderers (wgpu and glow): rounded corners with the shadow following them,
  maximized square and without a shadow.

### Other open PRs from the user's account (not this work)

- storytold/craft-libs#9729 (dock header drag) and its follow-ups: the dock-panel work, already this chat's.
- storytold/craft-libs#9776 (title bar move starts on press, Linux): the WordCraft chat's. No file overlap with the
  shadow work.

### Closed

- `addition-official/pdfcraft#1` (fork PR, app icon): closed; the blank icon was KDE's icon cache, not a bug.

## 4. craft-libs: the part that connects it all (ready, NOT a PR yet)

Branch `addition-official/craft-libs` `claude/frame-corners`, based on storytold/craft-libs `main` at `5569c8e`
(Dec 16). Commits, oldest first:

| Commit | What |
|---|---|
| `5e97982` | craft-window `shadow` module (`FrameShadow`, `band_for`, `transparent`), ui-contract `style::app_window_surface`, ui-shell `embed::{attach_frame_shadow, frame_shadow_input}` + painting from `embed::before_ui`, features (`craft-window/shadow`, `craft-ui-shell/frame-shadow`, `craft-ui/frame-shadow`, craft `ui-frame-shadow` / `window-shadow`), the `frame_shadow` example |
| `7e02e14` | **TEMP**: winit patched to `addition-official/winit` |
| `98ef238` | the theme's window edge (outline) drawn over the UI while floating |
| `0303d82` | switch to egui's `ViewportCommand::WindowFrame` (the renderer does corners + shadow); egui paints only the opaque fill under the UI and the outline over it |
| `7c96af0` | **TEMP**: egui patched to `addition-official/egui` |
| `430e957` | the example draws with wgpu by default (`FRAME_SHADOW_GLOW=1` for glow) |
| `29b119f` | **TEMP**: egui rev bump |

`claude/frame-shadow` (`98ef238`) is the older branch the above builds on; nothing else needs it.

How it works (current, single-window design):

- `craft_window::shadow::FrameShadow::attach(&Arc<winit::Window>, band) -> Option<Self>` (only on Wayland:
  `xdg_toplevel()` is Some), `input(ctx, &mut RawInput)` shrinks `raw.screen_rect` by the band so the UI lays out
  inside it, `paint(ctx, shadow, radius, fill, edge)` sends `ViewportCommand::WindowFrame` when it changes,
  paints the opaque fill on `LayerId::background()` before the UI, the outline on a Foreground layer, and starts
  `BeginResize` on a press in the band. `band_for(&Shadow)` = blur/2 + spread + |offset|, at least 1.
- Theme: `style::app_window_surface(ctx)` = `surface_style(Env::of_root(ctx).tokens, SurfaceKind::Floating)`:
  the theme's floating-window shadow (`values::WINDOW_SHADOW`, offset 10, blur 32, so a ~26 px band), radius
  (`shape.radius.window`) and edge (`line.border`). Theme tokens, per the craft rules (no hardcoded sizes/colors).
- Apps: make the root viewport transparent (`craft_window::shadow::transparent(builder)`) only on Wayland with the
  app's own bar, call `embed::attach_frame_shadow(ctx, cc.winit_window())` at creation, call
  `embed::frame_shadow_input(ctx, raw)` from `raw_input_hook`, and return a fully transparent `clear_color` when a
  shadow is attached (eframe's default clear color has alpha 180, which made the whole window see-through in an
  early test). `embed::before_ui` paints.

Checks that passed on this branch: `cargo fmt --check`, clippy `-D warnings` on craft-window (`--features shadow
--all-targets`), craft-ui-shell (`--features frame-shadow`), craft-ui-contract, all tests (craft-window 67,
craft-ui-shell 286). **Note:** with Rust 1.97 clippy, two existing lints in ui-contract
(`runtime/commands/board.rs:2628`, `runtime/keys/intents.rs:594`, `manual_option_zip`) fail on `main` too; they are
not ours (check with `-A clippy::manual_option_zip` only on the command line).

### To do on this branch before it becomes a PR

1. **Per-window (from the WordCraft chat's plan, section 5).** Today the attached shadow and the last
   `WindowFrame` are stored once per app (`ctx.data`, fixed `Id`s), `frame_shadow_input` is meant for the root's
   `raw_input_hook`, and painting runs from `embed::before_ui`, which is the **root pass only**. WordCraft has a
   hidden root and one window per document, so it would get nothing. Change: store per viewport (key by
   `ViewportId`), attach for any window (WordCraft will call it from eframe's `ViewportHooks::window_attached`),
   input per window (`ViewportHooks::raw_input`), **paint from a per-viewport pass hook** (find the right one in
   ui-contract's runtime; `register_begin_hook` in `runtime/frame.rs` is a candidate; check it runs for every
   viewport), forget the shadow when a window closes, keep the single-window calls working for PdfCraft, and add
   a test that two windows with different bands don't affect each other. Extend the example with a second window
   so the user can test both. Tell the user the plan in plain words first.
2. **Point the TEMP pins at the review-fix commits**: winit `294de74`, egui `c75beb3` (they're at the older ones).
3. **CHANGELOG.md**: craft-libs keeps one; add an "Unreleased" entry (the dock-panel PR #9729 did).
4. Before the PR: rebase on the newest craft-libs `main`, squash into clean commits, drop the TEMP commits.

## 5. The WordCraft chat's plan

https://github.com/addition-official/craft-libs/blob/claude/shadow-plan/shadow-plan.md (branch
`claude/shadow-plan`, only that file). Key points: WordCraft's root window is "windowless" on Wayland (ADR 0001,
its `main.rs`) and documents are their own windows; eframe in the egui version WordCraft uses has
`ViewportHooks::window_attached` and `ViewportHooks::raw_input` for every window; `WindowSpec::transparent` exists.
WordCraft defaults to X11 (XWayland) on KDE today, where none of this shows; storytold/wordcraft#5553 would make
Wayland the default (meanwhile File > Options > Advanced > Linux display server, or `WORDCRAFT_WAYLAND=1`). The
WordCraft side (~20 lines in `ChildWindows::window_attached` / `raw_input`) stays with the WordCraft chat, after
craft-libs merges. Dialogs stay flat.

## 6. Testing with the user (the example, not full builds)

The user tests on their laptop with craft-window's example, which builds in minutes:

```bash
git clone --depth 1 --branch claude/frame-corners https://github.com/addition-official/craft-libs ~/craft-libs-pr && cd ~/craft-libs-pr && nice -n 19 cargo run -p craft-window --features shadow --example frame_shadow -j 8
```

(If `~/craft-libs-pr` exists: `git fetch --depth 5 origin <branch> && git reset --hard FETCH_HEAD`.) The terminal
prints whether the band attached and the renderer. Ask for a corner screenshot over a white browser page, one over
the dark desktop, and maximized/snapped/resize checks. Use `nice -n 19` and `-j 8`; never a full PdfCraft release
build on the laptop.

Past findings worth knowing: the shadow was first invisible because `Painter::with_clip_rect` only narrows the
layer's clip (use `Painter::new` with the whole surface); the window was dim because the shadow was painted on top;
the user compared against a KDE-decorated window and the theme's floating-window shadow matches KWin's closely;
the outline mattered most on a dark desktop.

## 7. The personal build (GitHub Actions on the user's PdfCraft fork)

- Why: craft-libs and PdfCraft have ~1,500 open PRs each, so the shadow won't reach official releases soon. The
  user wants a personal PdfCraft with it (and later their approved dock-panel features).
- **Done:** Actions enabled on `addition-official/pdfcraft`. Branch `personal/build-check` = PdfCraft `v0.23.2` +
  `.github/workflows/personal-build.yml` (builds on push to `personal/**` or manually; ubuntu-22.04; frees disk;
  checks out storytold/craft-fonts at `b076417`; apt packages; stable Rust; `Swatinem/rust-cache@v2`
  (`shared-key: personal-linux`); `packaging/linux/package.sh --formats "appimage tar"` with
  `PDFCRAFT_BUILD_LABEL=personal`, so About shows "0.23.2 (personal)"; uploads the AppImage and tarball as an
  artifact for 30 days). Run #1 passed (plain v0.23.2). Run #2 filled the cache. This session can't read the
  Actions API through its proxy: the user reports results.
- **Agreed plan:** wait for winit#74 and egui#129 to merge (then the personal build needs no winit/egui forks).
  Then: one branch on craft-libs (PdfCraft's pinned craft-libs + the shadow + approved dock-panel features) and
  one `personal/pdfcraft` branch on PdfCraft (latest release + pins to that craft-libs branch + the hookup +
  the workflow). Each PdfCraft release: rebase both, push, GitHub builds. Only features the user has tested and
  approved go in. One build, one place.
- Facts: PdfCraft `v0.23.2` pins craft-libs `9888a58`, egui `f502528`, winit `0dfcec0` (`next`/`craft/0.30.13`
  have moved on since). A local, unpushed egui branch `personal/pdfcraft` was started on `f502528` and abandoned:
  porting `WindowFrame` there conflicted in five files with unrelated `next` changes; re-apply by hand if ever
  needed, or better, wait for the merge.
- To test a branch with a local craft-libs (fast rebuilds), PdfCraft branch `claude/frame-shadow-test` has
  `.cargo/local-craft-libs.toml` (patches all 87 craft crates to `../craft-libs`; leave hayro/krilla/linesweeper
  out). That branch is an old test of the first design; don't build on it.

## 8. Environment notes for the cloud session

- `gh api` can't write to storytold repos or read their Actions from this environment (`add_repo` with push is
  refused: no push access; read works through `search/issues` and anonymous git). To open a PR, give the user a
  prefilled link: `https://github.com/storytold/<repo>/compare/<base>...addition-official:<repo>:<branch>?quick_pull=1&title=<urlenc>&body=<urlenc>`.
  For reviews/CI details, a web-fetch subagent on the PR and its run pages works (logs need sign-in).
- PR descriptions follow `standards/pull-requests.md` in storytold/craft-contrib (gain, Part of/Fixes, what users
  saw, cause, what changed, tests, verification incl. what didn't run). Commit titles follow each repo's style
  ("Wayland: ...", "egui, eframe, ...: ...", "craft-window, craft-ui: ...").
- Clean room: don't read GPL code (e.g. the Zed editor). GPUI / gpui-component are Apache-2.0 if ever needed;
  this work didn't use them. jorgenask86's proof of concept on storytold/pdfcraft#1001 (border-only
  sctk-adwaita frame) is credited as prior art and wasn't used.
- Disk: full builds fill the session disk fast (target dirs reached 14-26 GB each); clean `target/` dirs when done.

## 9. Scheduled check

This chat had a daily 9:42 AM Central check of winit#74 and egui#129; it is deleted at handoff. If the user wants
it, set up one in the PdfCraft chat covering all open PRs (no nights: 9:42 AM Central, cron
`CRON_TZ=America/Chicago 42 9 * * *`), reporting only changes, never pushing or posting without the user.

## 10. Branches on the user's forks, and what to do with them

| Fork / branch | Status |
|---|---|
| winit `claude/wayland-client-inset` | **PR #74, keep** |
| winit `claude/wayland-client-inset-pdfcraft` | old test (feature on `0dfcec0`, without review fixes); delete when the personal build doesn't need it |
| egui `claude/window-corner-radius` | **PR #129, keep** |
| craft-libs `claude/frame-corners` | **the craft-libs part, keep; to do in section 4** |
| craft-libs `claude/frame-shadow` | ancestor of the above; can go after the craft-libs PR |
| craft-libs `claude/integrated-frame-shadow-pdfcraft` | obsolete first design; can be deleted |
| craft-libs `claude/shadow-plan` | the WordCraft chat's plan |
| craft-libs `claude/shadow-handoff` | this note |
| pdfcraft `personal/build-check` | the GitHub build workflow, tested; base for `personal/pdfcraft` later |
| pdfcraft `claude/frame-shadow-test` | obsolete test build of the first design; can be deleted |
| pdfcraft `claude/brave-gauss-szay46` | obsolete (app icon); the user was asked to delete it (this session can't) |

Deleting branches needs the user's OK; this session's proxy refuses branch deletion, so the user does it on GitHub
(Branches page, trash icon).
