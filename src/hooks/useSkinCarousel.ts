import { useCallback, useEffect, useRef, useState } from "react";
import { ensureChampions } from "./useChampions";
import {
  ensureChromaInfo,
  ensureSkinCatalog,
  ensureSkinIds,
  getSkinsGroupedForChampion,
} from "./useSkinData";
import { buildTiles, findSkin, folderNames, startingSkin } from "../lib/carousel";
import type { CarouselPosition, CarouselTile, SkinOption } from "../lib/carousel";
import { closeCarouselWindow, listDownloadedSkins, openCarouselWindow } from "../lib/commands";
import { pickWithAntiRepeat } from "../lib/pick";
import type { ChampSelect, Champion, SkinSelection } from "../types";

/** How long the carousel must rest on a skin before it is applied. */
const APPLY_DELAY_MS = 1000;

/** Champion name -> the last skin used in the carousel, or null for the default look. */
const LAST_PICKS_KEY = "onlyskinz_carousel_last";

function loadLastPicks(): Record<string, string | null> {
  try {
    return JSON.parse(localStorage.getItem(LAST_PICKS_KEY) ?? "{}") ?? {};
  } catch {
    return {};
  }
}

function saveLastPick(championName: string, option: SkinOption): void {
  const picks = loadLastPicks();
  picks[championName] = option.zipPath === null ? null : option.name;
  localStorage.setItem(LAST_PICKS_KEY, JSON.stringify(picks));
}

interface Carousel {
  champion: Champion;
  tiles: CarouselTile[];
  position: CarouselPosition;
  /** The option last used on each tile, so coming back to a skin keeps its chroma. */
  usedOptions: Record<number, number>;
}

async function loadCarousel(
  championId: number,
  godMode: boolean,
  selection: SkinSelection
): Promise<Carousel | null> {
  const [champions, downloads, skinIds] = await Promise.all([
    ensureChampions(),
    listDownloadedSkins(),
    // Without the catalog, downloads still show, just without grouping.
    ensureSkinIds().catch(() => null),
    ensureChromaInfo(),
    ensureSkinCatalog(),
  ]);
  const champion = champions.find((c) => c.key === String(championId));
  if (!champion) return null;

  const groups = skinIds ? getSkinsGroupedForChampion(champion, skinIds) : [];
  const folders = folderNames(champion, groups);
  const championDownloads = downloads.filter((d) => folders.includes(d.champion_name));
  const tiles = buildTiles(champion, groups, championDownloads);
  const start = startingSkin(
    championDownloads,
    {
      godMode,
      selected: folders.flatMap((name) => selection[name] ?? []),
      last: loadLastPicks()[champion.name] ?? undefined,
    },
    (candidates) => pickWithAntiRepeat(champion.name, candidates)
  );
  return { champion, tiles, position: findSkin(tiles, start), usedOptions: {} };
}

interface CarouselOptions {
  champSelect: ChampSelect;
  /** Whether to open when a champion is locked in. */
  enabled: boolean;
  godMode: boolean;
  selection: SkinSelection;
  /** Custom mods applied along with every skin. */
  customPaths: string[];
  apply: (zipPaths: string[]) => void;
  stop: () => void;
  /** Called when the carousel has skins to show, and when champ select is over. */
  onOpen: () => void;
  onEnd: () => void;
}

/**
 * Opens on the champion the player locks in, applies whichever skin the carousel
 * rests on, and empties when champ select ends.
 */
export function useSkinCarousel(options: CarouselOptions) {
  const { champSelect, enabled } = options;
  const { phase, lockedChampionId } = champSelect;
  const latest = useRef(options);
  latest.current = options;

  const [carousel, setCarousel] = useState<Carousel | null>(null);
  // The locked champion's name when none of its skins are downloaded.
  const [championWithoutSkins, setChampionWithoutSkins] = useState<string | null>(null);
  const [pending, setPending] = useState(false);
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const waiting = useRef<SkinOption | null>(null);
  const applied = useRef<SkinOption | null>(null);
  // The champion last handled in this champ select, so that losing sight of the
  // lock for a moment doesn't open the carousel again.
  const handledChampion = useRef<number | null>(null);

  const cancelApply = useCallback(() => {
    if (timer.current) clearTimeout(timer.current);
    timer.current = null;
    waiting.current = null;
    setPending(false);
  }, []);

  const applyNow = useCallback(() => {
    const option = waiting.current;
    cancelApply();
    if (!option || option === applied.current) return;
    applied.current = option;
    const { customPaths, apply, stop } = latest.current;
    const paths = option.zipPath === null ? customPaths : [option.zipPath, ...customPaths];
    if (paths.length > 0) apply(paths);
    else stop();
  }, [cancelApply]);

  const applySoon = useCallback(
    (option: SkinOption) => {
      cancelApply();
      if (option === applied.current) return;
      waiting.current = option;
      setPending(true);
      timer.current = setTimeout(applyNow, APPLY_DELAY_MS);
    },
    [applyNow, cancelApply]
  );

  useEffect(() => {
    if (phase !== "champSelect" || lockedChampionId === null || !enabled) return;
    if (lockedChampionId === handledChampion.current) return;
    let cancelled = false;
    const { godMode, selection } = latest.current;
    loadCarousel(lockedChampionId, godMode, selection)
      .catch(() => null)
      .then((next) => {
        if (cancelled) return;
        handledChampion.current = lockedChampionId;
        cancelApply();
        applied.current = null;
        const hasSkins = next !== null && next.tiles.length > 1;
        setChampionWithoutSkins(next && !hasSkins ? next.champion.name : null);
        setCarousel(hasSkins ? next : null);
        if (!hasSkins) return;
        latest.current.onOpen();
        applySoon(next.tiles[next.position.tile].options[next.position.option]);
        openCarouselWindow().catch(() => {});
      });
    return () => {
      cancelled = true;
    };
  }, [phase, lockedChampionId, enabled, applySoon, cancelApply]);

  useEffect(() => {
    if (phase === "champSelect") return;
    handledChampion.current = null;
    // The game is loading, so there is no time left to wait for a change of mind.
    if (phase === "gameStarting") applyNow();
    else cancelApply();
    setCarousel(null);
    setChampionWithoutSkins(null);
    closeCarouselWindow().catch(() => {});
    latest.current.onEnd();
  }, [phase, applyNow, cancelApply]);

  useEffect(() => cancelApply, [cancelApply]);

  const moveTo = useCallback(
    (position: CarouselPosition) => {
      if (!carousel) return;
      const option = carousel.tiles[position.tile].options[position.option];
      const { tile, option: used } = carousel.position;
      const usedOptions = { ...carousel.usedOptions, [tile]: used };
      setCarousel({ ...carousel, position, usedOptions });
      saveLastPick(carousel.champion.name, option);
      applySoon(option);
    },
    [carousel, applySoon]
  );

  /** Apply the skin in the center now, even if it already was. */
  const applyCentered = useCallback(() => {
    if (!carousel) return;
    const { tiles, position } = carousel;
    applied.current = null;
    waiting.current = tiles[position.tile].options[position.option];
    applyNow();
  }, [carousel, applyNow]);

  /** Drop a waiting change, and forget what was applied because it was stopped. */
  const forgetApplied = useCallback(() => {
    cancelApply();
    applied.current = null;
  }, [cancelApply]);

  return { carousel, championWithoutSkins, pending, moveTo, applyCentered, forgetApplied };
}
