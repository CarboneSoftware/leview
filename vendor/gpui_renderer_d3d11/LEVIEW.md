# Copy of `gpui_renderer_d3d11` for Leview

- Origin: `gpui_renderer_d3d11` 0.3.0 from crates.io, Apache-2.0 (`LICENSE-APACHE`).
- Why: mpv draws the video on a child window, and Windows puts GPUI's content below child windows. See
  decision `docs/decisions/0003-vendored-gpui-renderer.md`.

## The change

One argument in `DirectComposition::new`, file `src/directx_renderer.rs`, and the comment above it:

```diff
-        let comp_target = unsafe { comp_device.CreateTargetForHwnd(hwnd, false) }?;
+        // Leview: `true` puts GPUI's content above child windows, so controls cover the video.
+        let comp_target = unsafe { comp_device.CreateTargetForHwnd(hwnd, true) }?;
```

Nothing else differs. `Cargo.lock`, `Cargo.toml.orig` and the files that cargo adds to a download are left
out.

## When GPUI is upgraded

1. Change the versions of GPUI in the root `Cargo.toml`, remove `[patch.crates-io]` and run `cargo fetch`.
2. Replace `Cargo.toml`, `build.rs`, `LICENSE-APACHE` and `src/` here with those of the new version, from
   `%USERPROFILE%\.cargo\registry\src\`.
3. Make the change again, put `[patch.crates-io]` back and update the version in this file.
4. Compare both folders: only the lines above may differ.
5. Run `cargo xtask check`.

If GPUI offers a setting for this, delete the copy and mark decision 0003 as superseded.
