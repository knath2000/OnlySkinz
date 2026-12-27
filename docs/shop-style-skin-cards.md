# League-Shop-Style Skin Cards

Session date: 2026-12-27

Skin cards now look like the ones in the League shop: portrait art, a notched
gold frame, and a dark footer. Before this, each tab had its own copy of a plain
rounded card with cropped splash art. This is a frontend-only change.

## Where things live

| File | What it owns |
| --- | --- |
| `src/components/SkinCard.tsx` | `SkinCard`, `ChromaSwatch`, `ChromaDot`, `CardAction`, `SelectedBadge`, `chromaBackground` |
| `src/components/SkinMedia.tsx` | `SkinArt` (by champion id and skin number) and `SkinThumb` (by name) |
| `src/App.css`, `.skin-card*` | Frame, footer, selected and dimmed states, the gem |
| `src/hooks/useChampions.ts` | `loadingArtUrl`, next to `splashUrl` |

Every tab that shows skins or custom mods uses `SkinCard`. Change the look there,
not in the tabs.

## How the card works

- **Art** is Riot's 308x560 loading-screen image. It falls back to the splash art,
  then to "No preview". All 272 skins sampled had it, at about half the size of
  the splash art.
- **The frame** is a gradient clipped with `clip-path`; no Riot image assets are
  used. It is wider at the head and footer and steps in beside the art. The lower
  step must line up with the bottom of the art whatever the footer height, so the
  card is a size container and both are measured in `cqw` from `--art-h`.
- **Clicks:** the toggle button covers the card from behind. Corner actions and
  swatches are its siblings with a higher `z-index`, never nested in it, so
  clicking them does not select the card. They must stay inside
  `.skin-card-body`: `clip-path` creates a stacking context.
- **The cyan gem** appears only on selected cards, so it carries meaning.
- **Dimming** affects only the art, so names stay readable.
- **Swatches that can't be clicked** use `aria-disabled` rather than `disabled`,
  so they stay focusable and keep the tooltip with the chroma's full name.

## What each tab does

| Tab | Behavior |
| --- | --- |
| Champion page | Six columns. Clicking a chroma downloads only that chroma. The card's download button still gets the skin and all its chromas |
| My Skins | Same actions as before: select, star, delete, right-click a chroma to delete it |
| Favorites | Card grid. Click to select, star to remove. Replaces the rows with Select and Unfavorite buttons |
| Selected | Card grid. Click or X to deselect |
| Customs | Same card with a file icon as art |

Cards in a row share one height. A skin with many chromas therefore makes its
whole row tall; Worlds 2018 Kha'Zix, with 25, is the extreme case.

## Related fix

`useSkinData` loaded the CommunityDragon chroma data in the background but did not
regroup when it arrived. On a first launch, chromas could show as separate skins
until the champion page was reopened. It now regroups once the data lands.

## Verification

Type checks, Vitest and the Vite build passed. Every tab was then checked at
1280x720 in a browser, with the real catalog and art and simulated Tauri commands:

- Selecting, starring, deleting, and downloading one chroma
- The longest skin names, 25 chromas, a chroma owned without its base skin,
  missing art, an unavailable skin, and the patcher running
- Scrolling a 793-card My Skins list, with no jumps

Not verified: the packaged app, real downloads, and applying a skin in a game with
this change.

## Known issue, not changed here

`useVersionCheck.ts` looks for releases in `onlyleague/onlyskinz`. As of
2026-12-27 GitHub returns 404 for it, so the app never shows an update notice.
