# Apple Silicon (arm64) Build and Injector Fixes

Session date: 2026-11-26

OnlySkinz shipped an arm64 sidecar, but the injector had only ever been
validated on Intel. On Apple Silicon the built app could start and build
overlays, yet the patcher never found League's `fopen` import, so no skin was
applied. This note records the root causes and the fixes that make the arm64
path work.

## Root causes

### 1. League's arm64 slice uses chained fixups

The arm64 slice of the current `LeagueofLegends` binary has:

```text
LC_DYLD_CHAINED_FIXUPS
LC_DYLD_EXPORTS_TRIE
LC_SYMTAB
```

and **no** `LC_DYLD_INFO` / `LC_DYLD_INFO_ONLY`. The x86_64 slice still has
`LC_DYLD_INFO`.

`MachO::read_binding_lazy()` only understood the legacy lazy-bind stream, so
`binding_lazy` was empty on arm64 and `find_import_ptr("_fopen")` returned `0`.
`ctx.scan()` then threw `Failed to find fopen org`, which surfaced as a generic
patch failure and retry loop instead of an applied skin.

### 2. `__DATA_CONST.__got` is read-only after binding

The `_fopen` slot lives in `__DATA_CONST.__got` (section flags
`S_NON_LAZY_SYMBOL_POINTERS`; segment flag `SG_READ_ONLY`). Once dyld applies
the chained fixups, the segment is protected read-only. The arm64 Phase 2 code
wrote the hook pointer with `WriteMemory()` without first changing protection,
so `mach_vm_write` would fail with `KERN_PROTECTION_FAILURE`.

### 3. No initialization wait on the arm64 attach path

The x86_64 path calls `Process::WaitInitialized(5000)` before scanning. The
arm64 path attached and scanned immediately, so a very early process could still
be in dyld with no mapped `__TEXT` yet.

### 4. Sidecar deployment target followed the SDK

Without `CMAKE_OSX_DEPLOYMENT_TARGET`, CMake stamped the sidecar with the
builder's SDK version (observed `minos 27.2`), which would refuse to launch on
older Apple Silicon macOS versions. The Rust app was already `minos 11.0`.

## Changes

| File | Change |
|------|--------|
| `mod-tools/lib/patcher/utility/macho.hpp` | Parse `LC_DYLD_CHAINED_FIXUPS` (imports formats 1–3, pointer formats ARM64E / PTR_64 / PTR_64_OFFSET / USERLAND / USERLAND24). Each bound slot is registered in `binding_lazy` so `find_import_ptr()` keeps working. Also fixed `parse_file()` seeking to byte 2 instead of end-of-file. |
| `mod-tools/lib/patcher/patcher_macos_arm64.cpp` | Mark the `__got` slot writable with `VM_PROT_COPY` before writing the hook; wait for task initialization; log `scan ok: wad_verify=... fopen_slot=...`. |
| `.github/workflows/release.yaml` | Build the sidecar with `-DCMAKE_OSX_DEPLOYMENT_TARGET=11.0`. |

The existing arm64 `wad_verify` pattern still matches the current build:

```text
C3 24 80 52   mov w3, #0x126
04 20 80 52   mov w4, #0x100
94 04 00 ...  bl  wad_verify
```

`find_import_ptr("_fopen")` resolves to the `__got` slot at `0x10223ed80` for
this build; the `__stubs` entry that loads from it is at `0x101d9ab5c`.

## Build (Apple Silicon)

```bash
export PATH="/opt/homebrew/bin:$PATH"

cmake -S mod-tools -B mod-tools/build \
  -DCMAKE_BUILD_TYPE=Release \
  -DCMAKE_OSX_ARCHITECTURES=arm64 \
  -DCMAKE_OSX_DEPLOYMENT_TARGET=11.0
cmake --build mod-tools/build -j"$(sysctl -n hw.ncpu)"

mkdir -p src-tauri/binaries
cp mod-tools/build/mod-tools src-tauri/binaries/mod-tools-aarch64-apple-darwin
chmod +x src-tauri/binaries/mod-tools-aarch64-apple-darwin

npm ci

# Optional: the same checks CI runs
ctest --test-dir mod-tools/build --output-on-failure
cargo test --manifest-path src-tauri/Cargo.toml --lib
npm run typecheck && npm test

npm run tauri -- build --bundles app
```

The app is produced at:

```text
src-tauri/target/release/bundle/macos/OnlySkinz.app
```

Ad-hoc sign and clear quarantine for local testing:

```bash
codesign --force --deep --sign - src-tauri/target/release/bundle/macos/OnlySkinz.app
xattr -cr src-tauri/target/release/bundle/macos/OnlySkinz.app
```

Verify the bundled sidecar:

```bash
lipo -archs src-tauri/target/release/bundle/macos/OnlySkinz.app/Contents/MacOS/mod-tools
# arm64
otool -l src-tauri/target/release/bundle/macos/OnlySkinz.app/Contents/MacOS/mod-tools \
  | grep -A4 LC_BUILD_VERSION
# minos 11.0
```

## Testing on Silicon

1. Start the League client and leave it running.
2. Launch OnlySkinz; approve the admin prompt (`task_for_pid` requires root).
3. In Settings → Diagnostics, run `Scan` first. The patcher log should contain:

   ```text
   [patcher] scan ok: wad_verify=0x10139c70c fopen_slot=0x10223ed80
   ```

   The addresses can differ after a League patch; the line appearing at all is
   the important part.
4. Run `WAD`, `fopen`, then `Full` with no skins.
5. Apply one OnlySkinz-native skin and start a practice game.

The diagnostic log is at:

```text
~/Library/Application Support/com.onlyleague.onlyskinz/patcher-diagnostic.log
```

## Follow-up: overlay rejected as `WadFile mount failed / Inconsistent`

After the injector itself worked, an applied skin still did not appear and the
game exited before the loading screen with:

```text
Wrote soft repair file ... SOFT_REPAIR.
ALE-18967994 FATAL ERROR - Installation is corrupt. WadFile mount failed.
 - WadFile: DATA/FINAL/Champions/<Champion>.wad.client
 - Problem: Inconsistent
```

Two separate problems were behind the "default skin" then "repair" symptoms.

### 1. The overlay lived somewhere the game could not read

The app runs as root, so `app_data_dir()` resolved to
`/var/root/Library/Application Support/com.onlyleague.onlyskinz` (`0750
root:wheel`). The `fopen` hook redirected WAD reads there, the game (running as
the console user) got `EACCES`, and the hook fell back to the stock WAD.

**Fix:** `Workspace::open` in `src-tauri/src/workspace.rs` now resolves the
console user's Application Support directory (via `/dev/console` → `getpwuid`)
so the game can read the overlay.

### 2. `subchunk_index` was corrupted when rewriting WADs

The overlay mounted but failed Riot's consistency check. Comparing the overlay
against the real WAD showed **125 entries whose 24-bit `subchunk_index` had
changed**.

`Archive::read_from_toc` and `Archive::write_to_file` deduplicated entries by
checksum and reused the **first** entry's metadata. 174 checksum groups in this
WAD hold entries that share data but have different `subchunk_index` values, so
every duplicate inherited the wrong index and the game rejected the WAD.

**Fix (in `mod-tools/lib/wad/`):**

- `read_from_toc` no longer reuses a whole `EntryData` by checksum; it always
  builds from the entry's own `EntryLoc` (still a view, no data copy).
- `write_to_file` may still share data by checksum, but now keeps each entry's
  own `type` / `subchunk_count` / `subchunk_index` / `size_decompressed`.
- `EntryData::Impl::subchunk_index` widened from `uint16_t` to `uint32_t`
  (the field is 24-bit in `EntryV3_4`).

Offline check after the fix (`mkoverlay` on the same installed mod):

```text
entries real 1382  new 1383
extra 1  missing 0
changed subchunk_index: 0   (was 125)
```

Note this is not arm64-specific: any current League build with duplicate-data
ZstdMulti entries is affected, Intel included.

## Follow-up 2: `WadFile mount failed / Inconsistent` from cross-WAD entries

With the `subchunk_index` corruption fixed, the overlay still failed, same error.
The game's fatal handler prints an enum at `0x10139b194`; disassembling the only
call site that uses the "Inconsistent" value showed the check is a **cross-WAD
conflict resolver**: if two mounted WADs contain the same entry name with
different checksums, the mount is rejected.

The mod (`Primordian Briar (Catseye)`) changes four entries. Two of them
(`0x3f20f515f705f7e2`, `0x9144d26d7f271649`) also exist in
`DATA/FINAL/Maps/Shipping/Map11.wad.client` and `Map12.wad.client`. The overlay
changed them in `Briar.wad.client` only, so `Briar` and the maps disagreed and
the game refused to mount `Briar`.

`mkoverlay` used to fix this by copying the **whole** other WAD into the
overlay, which is what created the multi-GB `Map11`/`Map12` leak, and the
`/Maps/` filter then deleted those copies — reintroducing the disagreement.

**Fix** (`mod-tools/lib/wad/index.cpp`, `Index::add_overlay_mod`): entries that
also exist in another game WAD are no longer written into the champion overlay.
The base value is left in place, so every mount agrees. Entries unique to the
champion (or brand new, e.g. the mod's added file) are still applied. Nothing
leaks into the maps any more, so the `/Maps/` filter is gone. It also deleted map
WADs that an earlier mod had shipped on purpose (`Common.wad.client` in a Viego
skin). `mod-tools/tests/overlay_test.cpp` covers both cases.

Offline check after the fix:

```text
[INF] Skipping shared entry 0x3f20f515f705f7e2 from WAD/Briar.wad.client (present in another game wad)
[INF] Skipping shared entry 0x9144d26d7f271649 from WAD/Briar.wad.client (present in another game wad)
overlay: entries 1383  extra 1  missing 0  changed 2
  changed 0x418c1554e40dc12e -> also in: NOWHERE (safe)
  changed 0xf279b76afd0f0a62 -> also in: NOWHERE (safe)
  extra   0xdbbae407293bb760 -> also in: NOWHERE (safe)
```

**What this broke (fixed 2026-12-28):** the two skipped Briar entries are not
cosmetic. They are `Briar_Base.skn` and `Briar_Base.skl`, the champion's default
mesh and skeleton. Skins ship their own model under that path, so skipping it put
the skin's textures on the default model: colors, sections and face all landed in
the wrong places. In the game build of that date, 42 of 174 champions have their
default mesh or skeleton in another WAD (mostly Map11, Map12 and Map30).

`add_overlay_mod` now moves such an entry instead of dropping it. It stores the
mod's version under an unused path of the same length (`Briar_Base.skn` becomes
`Briar_Bas0.skn`) and rewrites that path in the mod's own `.bin` files. The
original path keeps the game's data, so every mount still agrees:

```text
[INF] Moved shared entry ASSETS/.../Base/Briar_Base.skn to ASSETS/.../Base/Briar_Bas0.skn
```

The new path has the same length because strings in a `.bin` follow their
length, and enclosing blocks store their size too.

**Verified in the game (2026-12-28):** Street Demons Briar and Prestige Money
Miser Mordekaiser (Vivid) were applied with this build, the log shows both
models moved, and Kalyan confirmed the skins look right. The game accepts model
files under names it does not ship. The other affected champions have not been
tried. If one of them looks scrambled, search `patcher-diagnostic.log` for
`Skipping shared entry`: that is a file the fix could not move.

**Trade-off:** a shared entry that none of the mod's `.bin` files names as an
`ASSETS/...` path is still skipped, and logged as `Skipping shared entry`. The
alternative, overlaying the full map WAD, is multiple GB.

## Follow-up 3: Rose `rose_sounds.json` (quiet/missing sounds)

A "Rose" skin replaces the champion's SFX **event** bank but keeps the actual
audio in the real skin's bank, and declares the missing link in
`META/rose_sounds.json`:

```json
{ "copies": [
  { "from": "ASSETS/Sounds/Wwise2016/SFX/Characters/Briar/Skins/Skin10/Briar_Skin10_SFX_audio.bnk",
    "to":   "ASSETS/Sounds/Wwise2016/SFX/Characters/Briar/Skins/Base/Briar_Base_SFX_audio.bnk",
    "wad": "Briar" }
] }
```

For this mod one of its five WAD entries is exactly
`.../Skins/Base/Briar_Base_SFX_events.bnk` (`0x418c1554e40dc12e`), so attack
events resolve to `Skin10` sound ids. Because OnlySkinz never applied the copy,
those ids were absent from the untouched `Base` audio bank and auto-attacks came
out near-silent.

**Fix:**

- `src-tauri/src/overlay.rs` parses each installed mod's
  `META/rose_sounds.json` and writes `<work>/rose_sounds.tsv`
  (`wad<TAB>from<TAB>to` per line), then passes `--rose:<tsv>` to `mkoverlay`.
- `mod-tools/main.cpp` `apply_rose_sounds` aliases the overlay entry at the `to`
  path to the game WAD's entry at the `from` path.

The `to` assets can be in a second WAD (localized voice banks live in
`<Champion>.<locale>.wad.client`), so the alias step finds the source by hash
across **all** game WADs and adds whichever target WAD it needs to the overlay.

Offline verification, all four copies applied:

```text
[INF] rose_sounds: ASSETS/.../Skin10/Briar_Skin10_VO_audio.bnk  -> ASSETS/.../Base/Briar_Base_VO_audio.bnk  in briar.en_us
[INF] rose_sounds: ASSETS/.../Skin10/Briar_Skin10_VO_events.bnk -> ASSETS/.../Base/Briar_Base_VO_events.bnk in briar.en_us
[INF] rose_sounds: ASSETS/.../Skin10/Briar_Skin10_VO_audio.wpk  -> ASSETS/.../Base/Briar_Base_VO_audio.wpk  in briar.en_us
[INF] rose_sounds: ASSETS/.../Skin10/Briar_Skin10_SFX_audio.bnk -> ASSETS/.../Base/Briar_Base_SFX_audio.bnk in briar
[INF] rose_sounds: applied 4 copies
SFX alias: OK
VO alias VO_audio.bnk: OK   VO_events.bnk: OK   VO_audio.wpk: OK
```

It is fully per-mod and generic: `overlay.rs` collects copies from **every**
installed mod, and `mkoverlay` applies them for whichever champion/locale WADs
they touch, so it is not Briar-specific.

**Stale base names:** Some packs were authored against an older patch and name
a bank that no longer exists, e.g. `DrMundo_Base2_SFX_audio.bnk` or
`MonkeyKing_Base2_VO_audio.bnk`. `apply_rose_sounds` now retries the copy with
the current `Base` name (and the same asset derived from the source skin path)
before skipping it, so already-downloaded skins do not need to be re-downloaded.
The diagnostic log records the fallback:

```text
[INF] rose_sounds: ASSETS/.../Skin04/DrMundo_Skin04_SFX_audio.bnk -> ASSETS/.../Base/DrMundo_Base2_SFX_audio.bnk (resolved to ASSETS/.../Base/DrMundo_Base_SFX_audio.bnk) in drmundo
```

**Safe fallback when custom audio is unavailable:** If a pack replaces a base
`*_events.bnk` but neither ships the matching `*_audio.bnk`/`*.wpk` nor aliases
one from the game, `mkoverlay` now puts the game's base event bank and its
matching audio entries back. The skin then uses the base skin's auto-attack,
ability, and voice-line sounds instead of going silent. This covers packs with
no `rose_sounds.json`, packs whose metadata cannot be resolved, and mods that
put localized VO entries in their champion WAD. The diagnostic log records it:

```text
[WRN] rose_sounds: no audio bank for ASSETS/.../Base/Briar_Base_VO_events.bnk; using base event/audio banks for briar.en_us
[INF] rose_sounds: restored 1 base event bank(s)
```

**Known limits:**

- The JSON spells paths with the building locale (`en_US` here). On a client
  running a different locale the source hash differs and that copy is skipped
  with a warning. SFX paths are locale-independent, so effects still apply.
- Entries shared with another game WAD (first follow-up) are still left at the
  base value.
- A pack that replaces audio banks but ships no `META/rose_sounds.json` cannot
  gain *custom* audio automatically; the safe fallback above keeps base sounds
  instead of silence. Re-downloading the pack (or asking its author to add the
  metadata) is required for its custom audio.