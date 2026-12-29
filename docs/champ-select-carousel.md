# Skin Carousel on Champion Lock-in

Session date: 2026-12-29

When you lock in a champion, OnlySkinz comes to the front as a 1024x576 window on
its Champ Select tab, showing that champion's downloaded skins in a carousel
modeled on League's. The
skin in the center is applied automatically. "Open on lock-in" in Settings turns
it off.

## Behavior

- **Opens** on lock-in, not on hover, and only if a skin is downloaded for the
  champion. ARAM champions count as locked as soon as they are dealt.
- **Starts on** GOD mode's random pick, else a skin selected in My Skins, else the
  last one used in the carousel, else the default look.
- **Applies** 1 second after the carousel stops moving, or at once if the game
  starts loading first. A dodge drops a change that wasn't applied yet.
- **Default look** (first tile) applies enabled custom mods only, or stops the
  patcher when there are none.
- **Ends** with champ select: the old window size and position come back, and so
  does the previous tab, unless the player had already switched tabs. Switching
  tabs during champ select keeps the skin and chroma.
- **The bottom bar's Apply** applies the centered skin on this tab, for a retry
  after an error or Stop. On other tabs it applies the My Skins selection.
- Carousel picks are stored apart from the My Skins selection and never change it.

## Where things are

| Part | Location |
|------|----------|
| Polling the League client, lock-in detection | `src-tauri/src/champ_select.rs` |
| Connection to the client's local API | `src-tauri/src/lcu.rs` |
| Shrinking, raising and restoring the window | `src-tauri/src/commands/window.rs` |
| Opening, delayed apply, ending | `src/hooks/useSkinCarousel.ts` |
| Tiles, starting skin, tile positions | `src/lib/carousel.ts` |
| UI | `src/components/SkinCarousel.tsx`, `ChromaPopup.tsx`, `.carousel*` and `.chroma-*` in `src/App.css` |

## Design notes

- **Lock-in** means the player has a champion and no unfinished `pick` action of
  their own in `/lol-champ-select/v1/session`. A `championId` alone also appears
  while hovering.
- **Polling is in Rust** because macOS slows down timers in a covered webview.
  `backgroundThrottling` is also disabled for the window (macOS 14+).
- **One failed poll doesn't end champ select.** It takes three in a row. If the
  client closes itself during champ select, that counts as the game starting.
- **Window calls are Rust commands.** The page had no permission for
  `setAlwaysOnTop` and `setFocus`, so raising the window at startup had been
  failing silently. The window floats above others for only 300 ms, so clicking
  League covers it as usual.
- **Sizes come from the client's stylesheet**, published by CommunityDragon
  (`rcp-fe-lol-champ-select.css`). The ring, dots, arrows and chroma button are
  drawn in SVG and CSS so no Riot files are in this public repo. Splash, tile and
  chroma art load from CommunityDragon. Riot's Beaufort font is licensed; Alegreya
  Sans stands in for it.
- **Wrapping** starts at 7 tiles. With fewer, the same tile would appear on both
  sides, so the arrows stop at the ends.

- **The layout is anchored to the bottom of the page**, so a banner or the download
  bar cuts off the splash and never the tiles.

## Checking UI changes

Check them in WebKit, the engine the app runs in, and not only in Chrome. The first
version's right arrow pointed left because WebKit ignores a `transform` attribute
on an `<svg>` element. A small `WKWebView` script that loads the dev server and
takes snapshots is enough. Turn off its window occlusion detection, or CSS
transitions stay frozen while the window is hidden.

## Limits

- Swiftplay can skip champ select, so the carousel may not appear there.
