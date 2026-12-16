# tao patches

`third/tao` is the pristine upstream `tauri-apps/tao` submodule. The root `Cargo.toml` points both
crates it publishes (`tao` and `tao-macros`) at it through `[patch.crates-io]`.

Why it is vendored: on Android, tao owns the glue between the app's Activities and Tauri windows
(`src/platform_impl/android/ndk_glue.rs`: the JNI entry points behind `android_binding!`, the
per-Activity contexts, which Activity a new window binds to, and the lifecycle events it forwards).
Kabegame runs several kinds of Activity in one process (the main screen, one `SurfActivity` per surf
session, crawler hosts), so changes to that glue belong in this series instead of being worked around
from Kotlin. See [cocs/surf/ANDROID_SURF.md](../../cocs/surf/ANDROID_SURF.md).

Scope: only the Android build uses this copy. `tauri-runtime-wry` requires `tao ^0.37`; the desktop
runtime `tauri-runtime-kbcef` requires `tao ^0.35` and keeps resolving from crates.io (a patch only
replaces requirements its version satisfies). `tao-macros` is patched as well because `wry`, tao 0.35
and tao 0.37 all depend on it: patching only `tao` would pull the submodule's `tao-macros` next to the
registry one.

## Upstream

- Repository: <https://github.com/tauri-apps/tao.git>
- Vendor base: `37b7e8bc` — tag `tao-v0.37.1`, the commit crates.io `tao` 0.37.1 was published from
  (per its `.cargo_vcs_info.json`, marked `dirty`). Compared file by file with the published crate:
  only `Cargo.lock` differs, and `Cargo.toml` matches the crate's `Cargo.toml.orig`.
- `tao-macros` at that commit is version 0.1.4. Its sources are identical to crates.io `tao-macros`
  0.1.4 (published from the older `e2885f78`); only `rust-version` moved from 1.74 to 1.85.

## Patches

- `01-android-window-activity-id.patch` — lets a window bind to an Activity that already exists.
  `WindowBuilderExtAndroid::with_activity_id(ActivityId)` (the Activity's wry id) uses the
  `activity_id` field `PlatformSpecificWindowBuilderAttributes` declared but nothing read. It wins
  over `with_activity_name` / `with_created_by_activity_name`, starts nothing, and building fails
  with `no available activity` when the Activity is not registered or already has a window.
  `AndroidContext.window_created`, which upstream filters on but never sets, is now maintained:
  `ndk_glue::claim_activity` sets it for `with_activity_id` and for Activities started by name, and
  `next_available_activity` sets it on the Activity it returns, so one Activity never backs two
  windows (the tao `WindowId` is the Activity id). `onCreate` keeps the flag when the same id
  registers again (configuration change, the window is still alive). `onDestroy` unregisters the
  Activity before sending `Destroyed` instead of after; otherwise a window could claim an Activity
  whose `Destroyed` event the event loop had already handled and would never be destroyed. The flag
  is not reset when a window goes away while its Activity lives (tao's Android `Window` has no
  `Drop`): after a failed webview creation the same Activity cannot be bound again. Re-check on
  bump: `Window::new`, every insert into / remove from `CONTEXTS`.
- `02-android-window-size-local-frame.patch` — `Window::outer_size` / `inner_size` read the window's
  own Activity's window manager instead of the one with the lowest id; `MonitorHandle::size` still
  uses the latter. Both go through `window_metrics_size`, which runs the JNI calls in a local frame:
  the event loop thread stays attached and never returns to Java, so `WindowMetrics`, `Rect`,
  `Display` and the rest used to pile up as local references and pinned the Activity they came from.
  Any exception still pending is cleared on every path. A window whose Activity is gone reports
  0×0. Re-check on bump: other JNI calls tao makes on the event loop thread (`create_activity` still
  leaves a class and a string reference per call; neither holds an Activity).

Apply the series before any cargo build that resolves these crates:

```bash
deno task patch tao   # or: deno task patch --all
```

## Re-vendor

1. Run `deno task patch tao -r` to restore the clean vendor tree.
2. Check out the upstream tag matching the `tao` version `tauri-runtime-wry` requires in
   `third/tauri/crates/tauri-runtime-wry/Cargo.toml`, and make sure it is the commit in the crates.io
   release's `.cargo_vcs_info.json`. Diff the published crate against the checkout (both `tao` and
   `tao-macros`).
3. Run `deno task patch tao --check`. Repair context drift, or drop patches upstream has made
   unnecessary.
4. Run `deno task check -c kabegame --mode android` and check that `Cargo.lock` still has a single
   `tao-macros`.
