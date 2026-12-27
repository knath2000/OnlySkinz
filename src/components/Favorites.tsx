import { useState, useEffect, useMemo } from "react";
import { Star, Search } from "lucide-react";
import { lookupChromaInfo, ensureChromaInfo } from "../hooks/useSkinData";
import { useCatalogVersion } from "../lib/catalog";
import { SkinThumb } from "./SkinMedia";
import { SkinCard, SelectedBadge, CardAction, ChromaDot } from "./SkinCard";
import { parseFavoriteKey } from "../lib/favorites";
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

interface FavoritesProps {
  downloads: DownloadedSkin[];
  patcherActive: boolean;
  selection: SkinSelection;
  onSelectionChange: (selection: SkinSelection) => void;
  favorites: Set<string>;
  onToggleFavorite: (championName: string, skinName: string) => void;
}

export default function Favorites({
  downloads,
  patcherActive,
  selection,
  onSelectionChange,
  favorites,
  onToggleFavorite,
}: FavoritesProps) {
  const chromaReady = useChromaReady();
  const [search, setSearch] = useState("");

  const toggleSelect = (championName: string, skinName: string) => {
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

  const entries = useMemo(() => {
    void chromaReady; // re-render once Community Dragon chroma data lands
    return [...favorites]
      .map((key) => {
        const { championName, skinName } = parseFavoriteKey(key);
        const dl =
          downloads.find((d) => d.champion_name === championName && d.skin_name === skinName) ??
          null;
        return { key, championName, skinName, dl, chroma: lookupChromaInfo(skinName) };
      })
      .sort(
        (a, b) =>
          a.championName.localeCompare(b.championName) || a.skinName.localeCompare(b.skinName)
      );
  }, [favorites, downloads, chromaReady]);

  const filtered = useMemo(() => {
    const query = search.trim().toLowerCase();
    if (!query) return entries;
    return entries.filter(
      (e) =>
        e.championName.toLowerCase().includes(query) || e.skinName.toLowerCase().includes(query)
    );
  }, [entries, search]);

  if (entries.length === 0) {
    return (
      <div className="flex h-full flex-col">
        <div className="border-border flex shrink-0 items-center border-b px-4 py-3">
          <span className="text-ink-muted text-sm select-none">0 favorites</span>
        </div>
        <div className="flex flex-1 flex-col items-center justify-center gap-3 px-6 text-center">
          <div className="bg-charcoal-300 flex h-12 w-12 items-center justify-center rounded-full">
            <Star size={20} strokeWidth={1.5} className="text-ink-muted" />
          </div>
          <div>
            <p className="text-ink-secondary text-sm">No favorites yet</p>
            <p className="text-ink-muted mt-1 text-xs">Star skins in My Skins to pin them here</p>
          </div>
        </div>
      </div>
    );
  }

  return (
    <div className="flex h-full flex-col">
      <div className="border-border flex shrink-0 items-center gap-3 border-b px-4 py-3">
        <span className="text-ink-muted text-sm tabular-nums select-none">
          {entries.length} {entries.length === 1 ? "favorite" : "favorites"}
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
            placeholder="Filter favorites"
            className="bg-charcoal-500 border-border text-ink placeholder:text-ink-muted focus:border-gold-500/60 w-full rounded-sm border py-1.5 pr-3 pl-8 text-sm transition-colors focus:outline-none"
          />
        </div>
      </div>

      <div className="flex-1 overflow-y-auto">
        {filtered.length === 0 && (
          <div className="text-ink-muted flex h-32 items-center justify-center text-sm">
            No favorites match "{search}"
          </div>
        )}

        <div className="grid grid-cols-6 gap-3 p-4">
          {filtered.map(({ key, championName, skinName, dl, chroma }) => {
            const isSelected = (selection[championName] ?? []).includes(skinName);
            return (
              <SkinCard
                key={key}
                name={skinName}
                eyebrow={championName}
                nameIcon={chroma && <ChromaDot colors={chroma.colors} />}
                art={<SkinThumb championName={championName} skinName={skinName} />}
                selected={isSelected}
                dimmed={patcherActive || !dl}
                notice={dl ? undefined : "Not downloaded"}
                title={dl ? skinName : `${skinName}\nDownload it again to apply`}
                onClick={() => toggleSelect(championName, skinName)}
                disabled={patcherActive || !dl}
                topRight={isSelected && <SelectedBadge />}
                topLeft={
                  <CardAction
                    label="Remove from favorites"
                    onClick={() => onToggleFavorite(championName, skinName)}
                  >
                    <Star size={12} strokeWidth={2} fill="currentColor" className="text-gold-400" />
                  </CardAction>
                }
              />
            );
          })}
        </div>
      </div>
    </div>
  );
}
