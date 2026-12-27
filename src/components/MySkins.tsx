import { useState, useEffect, useMemo } from "react";
import { Layers, Info, X, Search, Star } from "lucide-react";
import { lookupChromaInfo, ensureChromaInfo } from "../hooks/useSkinData";
import { useCatalogVersion } from "../lib/catalog";
import { SkinThumb, ChampAvatar } from "./SkinMedia";
import { SkinCard, SelectedBadge, CardAction, ChromaSwatch, chromaBackground } from "./SkinCard";
import { favoriteKey } from "../lib/favorites";
import type { DownloadedSkin, SkinSelection } from "../types";

function useChromaReady(): boolean {
  // Re-resolve chroma info when the catalog is refreshed.
  const version = useCatalogVersion();
  const [ready, setReady] = useState(false);
  useEffect(() => {
    let cancelled = false;
    ensureChromaInfo()
      .then(() => {
        if (!cancelled) setReady(true);
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [version]);
  return ready;
}

// base is null when the user only owns chromas of this base.
type DownloadGroup = {
  base: DownloadedSkin | null;
  baseSkinName: string;
  chromas: { dl: DownloadedSkin; colors: string[] }[];
};

interface MySkinsProps {
  downloads: DownloadedSkin[];
  patcherActive: boolean;
  selection: SkinSelection;
  onSelectionChange: (selection: SkinSelection) => void;
  onDelete: (championName: string, skinName: string) => Promise<void>;
  favorites: Set<string>;
  onToggleFavorite: (championName: string, skinName: string) => void;
}

export default function MySkins({
  downloads,
  patcherActive,
  selection,
  onSelectionChange,
  onDelete,
  favorites,
  onToggleFavorite,
}: MySkinsProps) {
  const chromaReady = useChromaReady(); // re-render once Community Dragon chroma data lands

  const toggleSkin = (championName: string, skinName: string) => {
    if (patcherActive) return;
    const current = selection[championName] ?? [];
    const next = { ...selection };
    if (current.includes(skinName)) {
      const remaining = current.filter((n) => n !== skinName);
      if (remaining.length > 0) next[championName] = remaining;
      else delete next[championName];
    } else {
      next[championName] = [...current, skinName];
    }
    onSelectionChange(next);
  };

  // Removes the given skins from a champion's selection (dropping the champion
  // entry entirely once nothing is left).
  const deselectSkins = (championName: string, skinNames: string[]) => {
    const current = selection[championName] ?? [];
    const remaining = current.filter((n) => !skinNames.includes(n));
    if (remaining.length === current.length) return;
    const next = { ...selection };
    if (remaining.length > 0) next[championName] = remaining;
    else delete next[championName];
    onSelectionChange(next);
  };

  const handleDelete = async (championName: string, skinName: string) => {
    if (patcherActive) return;
    // Also deselect if this skin was selected
    deselectSkins(championName, [skinName]);
    await onDelete(championName, skinName);
  };

  const handleDeleteGroup = async (championName: string, skinNames: string[]) => {
    if (patcherActive || skinNames.length === 0) return;
    deselectSkins(championName, skinNames);
    await Promise.all(skinNames.map((n) => onDelete(championName, n)));
  };

  const selectedCount = Object.values(selection).reduce((n, names) => n + names.length, 0);
  const [search, setSearch] = useState("");

  // Grouping scans the ~9k skin database per skin, so memoize it on downloads
  // (and chroma readiness) instead of rebuilding on every search/selection render.
  const grouped = useMemo(() => {
    void chromaReady; // recompute once Community Dragon chroma data lands
    const map = new Map<string, DownloadGroup[]>();
    for (const skin of downloads) {
      const champGroups = map.get(skin.champion_name) ?? [];
      const chromaInfo = lookupChromaInfo(skin.skin_name);
      if (chromaInfo) {
        let g = champGroups.find((g) => g.baseSkinName === chromaInfo.parentName);
        if (!g) {
          g = { base: null, baseSkinName: chromaInfo.parentName, chromas: [] };
          champGroups.push(g);
        }
        g.chromas.push({ dl: skin, colors: chromaInfo.colors });
      } else {
        let g = champGroups.find((g) => g.baseSkinName === skin.skin_name);
        if (!g) {
          g = { base: skin, baseSkinName: skin.skin_name, chromas: [] };
          champGroups.push(g);
        } else {
          g.base = skin;
        }
      }
      map.set(skin.champion_name, champGroups);
    }
    return map;
  }, [downloads, chromaReady]);

  const filteredEntries = useMemo(() => {
    const entries = [...grouped.entries()];
    const query = search.trim().toLowerCase();
    return query ? entries.filter(([champion]) => champion.toLowerCase().includes(query)) : entries;
  }, [grouped, search]);

  if (downloads.length === 0) {
    return (
      <div className="flex h-full flex-col">
        <div className="border-border flex shrink-0 items-center border-b px-4 py-3">
          <span className="text-ink-muted text-sm select-none">0 skins</span>
        </div>
        <div className="flex flex-1 flex-col items-center justify-center gap-3 px-6 text-center">
          <div className="bg-charcoal-300 flex h-12 w-12 items-center justify-center rounded-full">
            <Layers size={20} strokeWidth={1.5} className="text-ink-muted" />
          </div>
          <div>
            <p className="text-ink-secondary text-sm">No skins downloaded yet</p>
            <p className="text-ink-muted mt-1 text-xs">
              Browse champions and download skins to get started
            </p>
          </div>
        </div>
      </div>
    );
  }

  let baseSkinCount = 0;
  for (const groups of grouped.values()) baseSkinCount += groups.length;

  return (
    <div className="flex h-full flex-col">
      <div className="border-border flex shrink-0 items-center gap-3 border-b px-4 py-3">
        <span className="text-ink-muted text-sm tabular-nums select-none">
          {baseSkinCount} {baseSkinCount === 1 ? "skin" : "skins"}
        </span>

        <div className="relative max-w-64 flex-1">
          <Search
            size={14}
            strokeWidth={1.5}
            className="text-ink-muted pointer-events-none absolute top-1/2 left-2.5 -translate-y-1/2"
          />
          <input
            type="text"
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            placeholder="Filter by champion"
            className="bg-charcoal-500 border-border text-ink placeholder:text-ink-muted focus:border-gold-500/60 w-full rounded-sm border py-1.5 pr-3 pl-8 text-sm transition-colors focus:outline-none"
          />
        </div>

        {selectedCount > 0 && (
          <span className="text-gold-400 ml-auto text-sm font-medium tabular-nums select-none">
            {selectedCount} selected
          </span>
        )}
      </div>

      <div className="bg-gold-400/8 border-gold-400/15 mx-4 mt-3 mb-1 flex items-start gap-2.5 rounded-lg border px-3 py-2.5">
        <Info size={14} strokeWidth={1.5} className="text-gold-400 mt-0.5 shrink-0" />
        <p className="text-ink-secondary text-xs leading-relaxed">
          <span className="text-gold-400 font-medium">Keep the default skin</span> selected in
          champion select. If you use a skin you already own, it will override your patched one.
        </p>
      </div>

      <div className="flex-1 overflow-y-auto">
        <div className="flex flex-col">
          {filteredEntries.length === 0 && (
            <div className="text-ink-muted flex h-32 items-center justify-center text-sm">
              No champions match "{search}"
            </div>
          )}
          {filteredEntries.map(([champion, groups]) => {
            const selectedSkins = selection[champion] ?? [];
            const selectedSet = new Set(selectedSkins);
            const baseCount = groups.length;
            return (
              <div
                key={champion}
                className="cv-row border-border flex items-start gap-3 border-b px-4 py-3"
              >
                <div className="flex w-32 shrink-0 items-center gap-2.5 pt-0.5">
                  <ChampAvatar championName={champion} />
                  <div className="min-w-0">
                    <p className="text-ink truncate text-xs font-medium">{champion}</p>
                    <p className="text-ink-muted truncate text-[10px]">
                      {baseCount} {baseCount === 1 ? "skin" : "skins"}
                    </p>
                  </div>
                </div>

                <div className="flex min-w-0 flex-1 flex-wrap items-start gap-2.5">
                  {groups.map((group) => {
                    const baseSelected = selectedSet.has(group.baseSkinName);
                    const selectedChroma = group.chromas.find((c) =>
                      selectedSet.has(c.dl.skin_name)
                    );
                    const base = group.base;
                    const baseFav = base
                      ? favorites.has(favoriteKey(base.champion_name, base.skin_name))
                      : false;

                    return (
                      <div key={group.baseSkinName} className="w-26">
                        <SkinCard
                          name={group.baseSkinName}
                          art={<SkinThumb championName={champion} skinName={group.baseSkinName} />}
                          selected={baseSelected || !!selectedChroma}
                          dimmed={patcherActive || !base}
                          notice={base ? undefined : "Base not downloaded"}
                          title={
                            base
                              ? group.baseSkinName
                              : `${group.baseSkinName} (base not downloaded)`
                          }
                          onClick={
                            base ? () => toggleSkin(base.champion_name, base.skin_name) : undefined
                          }
                          disabled={patcherActive}
                          topLeft={
                            !patcherActive &&
                            base && (
                              <CardAction
                                danger
                                label={
                                  group.chromas.length > 0
                                    ? `Delete skin and ${group.chromas.length} chroma${group.chromas.length === 1 ? "" : "s"}`
                                    : "Delete skin"
                                }
                                onClick={() =>
                                  handleDeleteGroup(champion, [
                                    base.skin_name,
                                    ...group.chromas.map((c) => c.dl.skin_name),
                                  ])
                                }
                              >
                                <X size={11} strokeWidth={2.5} />
                              </CardAction>
                            )
                          }
                          topRight={
                            baseSelected ? (
                              <SelectedBadge />
                            ) : selectedChroma ? (
                              <span
                                className="block h-4.5 w-4.5 rounded-full border-2 border-white shadow-sm"
                                style={{ background: chromaBackground(selectedChroma.colors) }}
                                title={`Chroma: ${selectedChroma.dl.skin_name}`}
                              />
                            ) : null
                          }
                          artCorner={
                            base && (
                              <CardAction
                                label={baseFav ? "Remove from favorites" : "Add to favorites"}
                                onClick={() => onToggleFavorite(base.champion_name, base.skin_name)}
                              >
                                <Star
                                  size={12}
                                  strokeWidth={2}
                                  fill={baseFav ? "currentColor" : "none"}
                                  className={baseFav ? "text-gold-400" : ""}
                                />
                              </CardAction>
                            )
                          }
                        >
                          {group.chromas.length > 0 && (
                            <div className="mt-1 flex flex-wrap justify-center gap-x-[3px] gap-y-1">
                              {group.chromas.map((c) => {
                                const isFav = favorites.has(
                                  favoriteKey(c.dl.champion_name, c.dl.skin_name)
                                );
                                return (
                                  <div
                                    key={c.dl.skin_name}
                                    className="flex flex-col items-center gap-0.5"
                                  >
                                    <ChromaSwatch
                                      label={`${c.dl.skin_name}\n(right-click to delete)`}
                                      colors={c.colors}
                                      selected={selectedSet.has(c.dl.skin_name)}
                                      dimmed={patcherActive}
                                      onClick={
                                        patcherActive
                                          ? undefined
                                          : () => toggleSkin(c.dl.champion_name, c.dl.skin_name)
                                      }
                                      onContextMenu={(e) => {
                                        e.preventDefault();
                                        handleDelete(c.dl.champion_name, c.dl.skin_name);
                                      }}
                                    />
                                    <button
                                      onClick={() =>
                                        onToggleFavorite(c.dl.champion_name, c.dl.skin_name)
                                      }
                                      className="focus-visible:outline-gold-200 relative z-20 flex h-4 w-4.5 cursor-pointer items-center justify-center focus-visible:outline-2"
                                      title={isFav ? "Remove from favorites" : "Add to favorites"}
                                      aria-label={`${isFav ? "Remove from" : "Add to"} favorites: ${c.dl.skin_name}`}
                                    >
                                      <Star
                                        size={11}
                                        strokeWidth={2}
                                        fill={isFav ? "currentColor" : "none"}
                                        className={
                                          isFav
                                            ? "text-gold-400"
                                            : "text-ink-muted hover:text-gold-400"
                                        }
                                      />
                                    </button>
                                  </div>
                                );
                              })}
                            </div>
                          )}
                        </SkinCard>
                      </div>
                    );
                  })}
                </div>
              </div>
            );
          })}
        </div>
      </div>
    </div>
  );
}
