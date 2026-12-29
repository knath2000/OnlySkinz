import { lookupChromaInfo } from "../hooks/useSkinData";
import type { DownloadedSkin } from "../types";

const GOD_LAST_KEY = "onlyskinz_god_last_skin";

// Base-skin name shared by a skin and all of its chromas, so GOD mode can avoid
// re-applying the same skin group two games in a row (e.g. "Mecha Aatrox" and
// "Mecha Aatrox (Obsidian)").
function skinGroupName(skinName: string): string {
  return lookupChromaInfo(skinName)?.parentName ?? skinName;
}

/// Picks a random candidate for a champion, avoiding the same skin group
/// (base skin + its chromas) that was picked for that champion last time.
/// The shared history is also used by GOD mode.
export function pickWithAntiRepeat(
  championName: string,
  candidates: DownloadedSkin[]
): DownloadedSkin {
  let history: Record<string, string> = {};
  try {
    history = JSON.parse(localStorage.getItem(GOD_LAST_KEY) ?? "{}");
  } catch {}
  const lastGroup = history[championName];
  const pool = lastGroup
    ? candidates.filter((c) => skinGroupName(c.skin_name) !== lastGroup)
    : candidates;
  const source = pool.length > 0 ? pool : candidates;
  const pick = source[Math.floor(Math.random() * source.length)];
  history[championName] = skinGroupName(pick.skin_name);
  localStorage.setItem(GOD_LAST_KEY, JSON.stringify(history));
  return pick;
}
