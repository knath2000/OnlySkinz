import { expect, test } from "vitest";
import {
  buildTiles,
  findSkin,
  folderNames,
  startingSkin,
  stepTile,
  tileOffset,
  tileSlot,
} from "./carousel";
import type { Chroma, DownloadedSkin, Skin, SkinGroup } from "../types";

const mordekaiser = { id: "Mordekaiser", key: "82", name: "Mordekaiser", title: "", tags: [] };

function skin(num: number, name: string): Skin {
  return {
    id: String(82000 + num),
    num,
    name,
    championId: "Mordekaiser",
    championName: "Mordekaiser",
  };
}

function chroma(num: number, name: string, parentName: string): Chroma {
  return { ...skin(num, name), parentName, colors: ["#fff", "#000"] };
}

function download(skinName: string): DownloadedSkin {
  return {
    champion_name: "Mordekaiser",
    skin_name: skinName,
    zip_path: `/skins/${skinName}`,
    size: 1,
  };
}

const groups: SkinGroup[] = [
  { base: skin(1, "Dragon Knight"), chromas: [] },
  {
    base: skin(6, "Dark Star"),
    chromas: [
      chroma(7, "Dark Star (Pearl)", "Dark Star"),
      chroma(8, "Dark Star (Ruby)", "Dark Star"),
    ],
  },
];

test("tiles are the default look and downloaded skins only", () => {
  const tiles = buildTiles(mordekaiser, groups, [
    download("Dark Star (Ruby)"),
    download("Dark Star"),
  ]);
  expect(tiles.map((t) => [t.artId, t.options.map((o) => o.name)])).toEqual([
    [82000, ["Mordekaiser"]],
    [82006, ["Dark Star", "Dark Star (Ruby)"]],
  ]);
  expect(tiles[0].options[0].zipPath).toBeNull();
});

test("a chroma without its base skin keeps the base art and offers only itself", () => {
  const tiles = buildTiles(mordekaiser, groups, [download("Dark Star (Pearl)")]);
  expect(tiles[1].artId).toBe(82006);
  expect(tiles[1].options).toEqual([
    {
      name: "Dark Star (Pearl)",
      id: 82007,
      colors: ["#fff", "#000"],
      zipPath: "/skins/Dark Star (Pearl)",
    },
  ]);
});

test("nothing downloaded leaves only the default look", () => {
  expect(buildTiles(mordekaiser, groups, [])).toHaveLength(1);
});

test("downloads missing from the catalog, or with no catalog at all, are kept", () => {
  for (const known of [groups, []]) {
    const tiles = buildTiles(mordekaiser, known, [download("Retired Skin")]);
    expect(tiles[1].options[0]).toMatchObject({ name: "Retired Skin", id: null });
  }
});

test("skins may be filed under the repo's champion name", () => {
  const nunu = { ...mordekaiser, name: "Nunu & Willump" };
  const base = { ...skin(1, "Sasquatch"), championName: "Nunu" };
  expect(folderNames(nunu, [{ base, chromas: [] }])).toEqual(["Nunu & Willump", "Nunu"]);
  expect(folderNames(mordekaiser, groups)).toEqual(["Mordekaiser"]);
});

test("a skin is found by name, and anything else is the default look", () => {
  const tiles = buildTiles(mordekaiser, groups, [
    download("Dark Star"),
    download("Dark Star (Ruby)"),
  ]);
  expect(findSkin(tiles, "Dark Star (Ruby)")).toEqual({ tile: 1, option: 1 });
  expect(findSkin(tiles, "Deleted Skin")).toEqual({ tile: 0, option: 0 });
  expect(findSkin(tiles, undefined)).toEqual({ tile: 0, option: 0 });
});

test("the starting skin prefers GOD mode, then My Skins, then the last one used", () => {
  const downloads = [download("Dragon Knight"), download("Dark Star")];
  const first = (candidates: DownloadedSkin[]) => candidates[0];
  const start = (godMode: boolean, selected: string[], last?: string) =>
    startingSkin(downloads, { godMode, selected, last }, first);
  expect(start(true, ["Dark Star"], "Dark Star")).toBe("Dragon Knight");
  expect(start(false, ["Dark Star"], "Dragon Knight")).toBe("Dark Star");
  expect(start(false, ["Not Downloaded"], "Dragon Knight")).toBe("Dragon Knight");
  expect(start(false, [])).toBeUndefined();
});

test("stepping stops at the ends until there are enough tiles to wrap", () => {
  expect(stepTile(0, -1, 6)).toBe(0);
  expect(stepTile(5, 1, 6)).toBe(5);
  expect(stepTile(0, -1, 7)).toBe(6);
  expect(stepTile(6, 1, 7)).toBe(0);
});

test("for 1 to 25 tiles, no place is shared and the nearest tiles are visible", () => {
  for (let count = 1; count <= 25; count++) {
    for (let center = 0; center < count; center++) {
      const offsets = Array.from({ length: count }, (_, tile) => tileOffset(tile, center, count));
      expect(new Set(offsets).size).toBe(count);
      expect(offsets[center]).toBe(0);
      const visible = offsets.filter((offset) => tileSlot(offset).visible).length;
      if (count >= 7) expect(visible).toBe(5);
      else expect(visible).toBe(offsets.filter((offset) => Math.abs(offset) <= 2).length);
      const next = stepTile(center, 1, count);
      if (next !== center) expect(tileOffset(next, center, count)).toBe(1);
    }
  }
});

test("slots match the League client", () => {
  expect([-3, -2, -1, 0, 1, 2].map((offset) => tileSlot(offset).left)).toEqual([
    -18, 0.5, 19, 37.5, 66, 84.5,
  ]);
});
