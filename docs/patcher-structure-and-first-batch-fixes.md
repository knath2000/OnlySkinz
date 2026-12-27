# Patcher Structure, First Batch of Fixes, and Release Checks

Session date: 2026-12-27

This was the first approved part of the code improvement plan: five bug fixes,
a split of the 1,143-line `commands/patcher.rs`, and checks that run before a
release.

## How an apply is organised now

| File in `src-tauri/src` | What it owns |
| --- | --- |
| `patcher.rs` | The run: start, stop, status, and the injector process |
| `overlay.rs` | Importing skins and building the overlay, including Rose sound copies |
| `game_build.rs` | Which League build is installed, the overlay stamp, the stale sweep, the last applied build |
| `mod_tools.rs` | Finding and running the `mod-tools` program |
| `workspace.rs` | The work folder and the diagnostic log |
| `console_user.rs` | The person logged in at the screen (the app itself runs as root) |
| `commands/*.rs` | Thin Tauri commands over the modules above |

Rules worth keeping:

- **One run at a time.** A run holds the `running` lock until its process has
  exited, and the next run waits for it. Two live injectors on the same game make
  the kernel kill the newer one.
- **Start and stop only change which run is current.** The run notices, shuts
  down its own process, and can no longer change the status shown in the app.
- **An injector is only forced to quit when a newer run needs it gone.** It may be
  holding the game suspended in the middle of a patch. A plain Stop asks and then
  waits for as long as it takes.
- **Clearing patcher data needs the same lock**, so it is refused while a build or
  a stopping injector still uses the files.

## Bugs fixed

1. **Dropped map files.** `mkoverlay` deleted map WADs that an earlier mod had
   shipped. Viego lost `Common.wad.client` unless it was applied last. See
   [`overlay-map-wad-preflight.md`](./overlay-map-wad-preflight.md).
2. **Stop.** Stopping during import or overlay building let the patcher start
   later anyway.
3. **Injector test.** It could start beside a running patcher, and stayed on
   "waiting for game" if it failed to start.
4. **Launch at login.** The Tauri autostart plugin wrote to root's home, where no
   login reads it. `commands/autostart.rs` now writes
   `~/Library/LaunchAgents/OnlySkinz.plist` for the logged-in user. Anyone who had
   it on needs to turn it on again.
5. **Batch downloads.** Failures were dropped silently. The app now names the
   skins that failed. A zip is written as `.zip.part` and renamed once complete.

## Checks

`.github/workflows/checks.yaml` runs on pull requests, and `release.yaml` runs it
before building. To run the same checks locally, build `mod-tools` first (see
[`apple-silicon-build.md`](./apple-silicon-build.md)), then:

```bash
npm run typecheck && npm test
ctest --test-dir mod-tools/build --output-on-failure
cargo test --manifest-path src-tauri/Cargo.toml --lib
```

The patcher tests in `src-tauri/src/patcher.rs` use a shell script in place of
`mod-tools`, so they need neither the game nor root.

Every push to `main` publishes a release once these checks pass.

## Verified, and not verified

Verified:

- All checks pass locally from a clean clone, and the full app builds.
- An overlay built from six installed skins with Viego first now contains
  `Common.wad.client`. Every other WAD has the same size as before.

Not verified yet:

- Applying skins in a real game with this build.
- Launch at login through a real log out and log in.

## Still to do

The remaining plan steps are not approved yet: Phase 2 steps 3 to 6 and Phase 3.
Step 3 replaces the errors that are matched by their text (for example "needs an
update" in `App.tsx`) with typed ones.
