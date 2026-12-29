import { getSplashNum, lookupSplashNum } from "../hooks/useSkinData";
import type { Champion, DownloadedSkin, SkinGroup } from "../types";

/** Something the carousel can apply: a skin, one of its chromas, or no skin. */
export interface SkinOption {
  name: string;
  /** Riot's skin id, or null for a download the catalog doesn't know. */
  id: number | null;
  colors: string[];
  /** Null for the champion's default look. */
  zipPath: string | null;
}

export interface CarouselTile {
  /** Riot's skin id for the splash and tile art, shared by a skin's chromas. */
  artId: number;
  /** The skin and its chromas, downloaded ones only. Never empty. */
  options: SkinOption[];
}

/** A position in the carousel: which tile, and which of its options. */
export interface CarouselPosition {
  tile: number;
  option: number;
}

/** With fewer tiles, wrapping would show the same one on both sides. */
const MIN_TILES_TO_WRAP = 7;

/** Tiles shown on each side of the center one. */
const VISIBLE_SIDE_TILES = 2;

/** Names a champion's skins may be filed under: the skin repo's can differ from Riot's. */
export function folderNames(champion: Champion, groups: SkinGroup[]): string[] {
  return [...new Set([champion.name, ...groups.map((g) => g.base.championName)])];
}

/**
 * The champion's default look, then every downloaded skin in release order.
 * Returns only the default look when nothing is downloaded.
 */
export function buildTiles(
  champion: Champion,
  groups: SkinGroup[],
  championDownloads: DownloadedSkin[]
): CarouselTile[] {
  const championKey = parseInt(champion.key, 10);
  const artId = (num: number) => championKey * 1000 + num;
  const downloaded = new Map(championDownloads.map((d) => [d.skin_name, d.zip_path]));

  const tiles: CarouselTile[] = [
    {
      artId: artId(0),
      options: [{ name: champion.name, id: artId(0), colors: [], zipPath: null }],
    },
  ];

  for (const { base, chromas } of groups) {
    const options: SkinOption[] = [];
    for (const skin of [{ ...base, colors: [] as string[] }, ...chromas]) {
      const zipPath = downloaded.get(skin.name);
      if (zipPath === undefined) continue;
      downloaded.delete(skin.name);
      options.push({ name: skin.name, id: parseInt(skin.id, 10), colors: skin.colors, zipPath });
    }
    if (options.length > 0) tiles.push({ artId: artId(getSplashNum(base)), options });
  }

  // Downloads the catalog no longer lists are still usable.
  for (const [name, zipPath] of downloaded) {
    tiles.push({
      artId: artId(lookupSplashNum(name) ?? 0),
      options: [{ name, id: null, colors: [], zipPath }],
    });
  }

  return tiles;
}

/** Where a skin is, or the default look if it isn't in the carousel. */
export function findSkin(tiles: CarouselTile[], skinName: string | undefined): CarouselPosition {
  // The default tile is skipped: it shares its name with no skin.
  for (let tile = 1; tile < tiles.length; tile++) {
    const option = tiles[tile].options.findIndex((o) => o.name === skinName);
    if (option !== -1) return { tile, option };
  }
  return { tile: 0, option: 0 };
}

/**
 * The skin to open on: a random one in GOD mode, else one selected in My Skins,
 * else the last one used in the carousel.
 */
export function startingSkin(
  downloads: DownloadedSkin[],
  { godMode, selected, last }: { godMode: boolean; selected: string[]; last: string | undefined },
  pick: (candidates: DownloadedSkin[]) => DownloadedSkin
): string | undefined {
  const candidates = godMode ? downloads : downloads.filter((d) => selected.includes(d.skin_name));
  return candidates.length > 0 ? pick(candidates).skin_name : last;
}

/** The tile `delta` steps away. Wraps around like League once there are enough. */
export function stepTile(current: number, delta: number, count: number): number {
  const next = current + delta;
  if (count >= MIN_TILES_TO_WRAP) return ((next % count) + count) % count;
  return Math.min(Math.max(next, 0), count - 1);
}

/** How many places a tile sits to the right of the center one, by the shortest way. */
export function tileOffset(tile: number, center: number, count: number): number {
  const offset = tile - center;
  if (count < MIN_TILES_TO_WRAP) return offset;
  const half = Math.floor(count / 2);
  return ((((offset + half) % count) + count) % count) - half;
}

/** A tile's left edge as a percentage of the track, as in the League client. */
export function tileSlot(offset: number): { left: number; visible: boolean } {
  const edge = VISIBLE_SIDE_TILES + 1;
  const place = Math.min(Math.max(offset, -edge), edge);
  return {
    left: (place > 0 ? 47.5 : 37.5) + 18.5 * place,
    visible: Math.abs(offset) <= VISIBLE_SIDE_TILES,
  };
}
