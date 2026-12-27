import { useMemo } from "react";
import { ArrowLeft, Download, Check, Loader2 } from "lucide-react";
import { useSkinData, skinDownloadUrl, isSkinAvailable, getSplashNum } from "../hooks/useSkinData";
import { championAvatar } from "../hooks/useChampions";
import { SkinCard, ChromaSwatch } from "./SkinCard";
import { SkinArt } from "./SkinMedia";
import type { Champion, Skin, SkinGroup } from "../types";

interface ChampionDetailProps {
  champion: Champion;
  onBack: () => void;
  isDownloaded: (championName: string, skinName: string) => boolean;
  downloading: string | null;
  onDownload: (url: string, championName: string, skinName: string) => void;
  onDownloadAll: (items: { url: string; championName: string; skinName: string }[]) => void;
}

interface SkinState {
  downloaded: boolean;
  isDownloading: boolean;
  available: boolean;
  url: string | null;
}

function BrowseCard({
  group,
  downloadKeyState,
  busy,
  onDownloadSkin,
  onDownloadGroup,
}: {
  group: SkinGroup;
  downloadKeyState: (skin: Skin) => SkinState;
  busy: boolean;
  onDownloadSkin: (skin: Skin) => void;
  onDownloadGroup: (group: SkinGroup) => void;
}) {
  const baseState = downloadKeyState(group.base);
  const downloadLabel =
    group.chromas.length > 0
      ? `Download skin and ${group.chromas.length} chroma${group.chromas.length === 1 ? "" : "s"}`
      : "Download";

  return (
    <SkinCard
      name={group.base.name}
      art={<SkinArt championId={group.base.championId} num={getSplashNum(group.base)} />}
      dimmed={!baseState.available}
      notice={baseState.available ? undefined : "Not available"}
      topRight={
        baseState.downloaded ? (
          <span
            title="Downloaded"
            className="bg-success/90 flex h-5.5 w-5.5 items-center justify-center rounded-full border border-white/20 shadow-lg"
          >
            <Check size={12} strokeWidth={2.5} className="text-white" />
          </span>
        ) : baseState.isDownloading ? (
          <span className="bg-gold-400/90 flex h-5.5 w-5.5 items-center justify-center rounded-full shadow-lg">
            <Loader2 size={12} strokeWidth={2} className="animate-spin text-white" />
          </span>
        ) : baseState.available && !busy ? (
          <button
            onClick={() => onDownloadGroup(group)}
            className="bg-charcoal-600/80 hover:bg-gold-400 hover:text-charcoal-600 focus-visible:outline-gold-200 flex h-5.5 w-5.5 cursor-pointer items-center justify-center rounded-full text-white opacity-0 shadow-lg transition-colors group-hover:opacity-100 focus-visible:opacity-100 focus-visible:outline-2"
            title={downloadLabel}
            aria-label={`${downloadLabel}: ${group.base.name}`}
          >
            <Download size={12} strokeWidth={2} />
          </button>
        ) : null
      }
    >
      {group.chromas.length > 0 && (
        <div className="mt-1 flex flex-wrap justify-center gap-[3px]">
          {group.chromas.map((chroma) => {
            const cs = downloadKeyState(chroma);
            const canDownload = cs.available && !cs.downloaded && !busy;
            const hint = !cs.available
              ? "not available"
              : cs.downloaded
                ? "downloaded"
                : cs.isDownloading
                  ? "downloading"
                  : busy
                    ? "wait for the current download"
                    : "click to download";
            return (
              <ChromaSwatch
                key={chroma.id}
                label={`${chroma.name} (${hint})`}
                colors={chroma.colors}
                checked={cs.downloaded}
                loading={cs.isDownloading}
                dimmed={!cs.available}
                onClick={canDownload ? () => onDownloadSkin(chroma) : undefined}
              />
            );
          })}
        </div>
      )}
    </SkinCard>
  );
}

export default function ChampionDetail({
  champion,
  onBack,
  isDownloaded,
  downloading,
  onDownload,
  onDownloadAll,
}: ChampionDetailProps) {
  const { skins, groups, loading, error } = useSkinData(champion);

  const busy = downloading !== null;
  // isDownloaded/isSkinAvailable/skinDownloadUrl are not cheap to call per card
  // and per chroma on every render, so build the whole state map once.
  const skinState = useMemo(() => {
    const map = new Map<string, SkinState>();
    for (const s of skins) {
      map.set(s.id, {
        downloaded: isDownloaded(s.championName, s.name),
        isDownloading: downloading === `${s.championName}/${s.name}`,
        available: isSkinAvailable(s),
        url: skinDownloadUrl(s),
      });
    }
    return map;
  }, [skins, isDownloaded, downloading]);

  const notDownloaded = useMemo(
    () => skins.filter((s) => !isDownloaded(s.championName, s.name) && isSkinAvailable(s)),
    [skins, isDownloaded]
  );
  const allDownloaded = notDownloaded.length === 0 && skins.length > 0;

  const downloadKeyState = (skin: Skin) =>
    skinState.get(skin.id) ?? {
      downloaded: false,
      isDownloading: false,
      available: false,
      url: null,
    };

  const handleDownloadAll = () => {
    const items: { url: string; championName: string; skinName: string }[] = [];
    for (const s of notDownloaded) {
      const url = skinDownloadUrl(s);
      if (url) {
        items.push({ url, championName: s.championName, skinName: s.name });
      }
    }
    if (items.length > 0) onDownloadAll(items);
  };

  const handleDownloadSkin = (skin: Skin) => {
    const url = skinDownloadUrl(skin);
    if (url) onDownload(url, skin.championName, skin.name);
  };

  const handleDownloadGroup = (group: SkinGroup) => {
    const items: { url: string; championName: string; skinName: string }[] = [];
    const candidates: Skin[] = [group.base, ...group.chromas];
    for (const s of candidates) {
      if (isDownloaded(s.championName, s.name)) continue;
      const url = skinDownloadUrl(s);
      if (!url) continue;
      items.push({ url, championName: s.championName, skinName: s.name });
    }
    if (items.length === 1) {
      onDownload(items[0].url, items[0].championName, items[0].skinName);
    } else if (items.length > 1) {
      onDownloadAll(items);
    }
  };

  return (
    <div className="flex h-full flex-col">
      <div className="border-border flex shrink-0 items-center gap-3 border-b px-4 py-2.5">
        <button
          onClick={onBack}
          className="hover:bg-charcoal-200 text-ink-muted hover:text-ink -ml-1 flex h-8 w-8 cursor-pointer items-center justify-center rounded-md transition-colors"
        >
          <ArrowLeft size={20} strokeWidth={1.5} />
        </button>

        <img
          src={championAvatar(champion.id)}
          alt={champion.name}
          className="h-7 w-7 rounded-sm"
          draggable={false}
        />

        <div className="flex min-w-0 items-baseline gap-2">
          <span className="text-ink truncate text-sm font-medium">{champion.name}</span>
          <span className="text-ink-muted hidden truncate text-xs sm:inline">{champion.title}</span>
        </div>

        <div className="ml-auto flex shrink-0 items-center gap-3">
          {!loading && (
            <span className="text-ink-muted text-[11px] tabular-nums select-none">
              {groups.length} {groups.length === 1 ? "skin" : "skins"}
            </span>
          )}

          {!loading && skins.length > 0 && !allDownloaded && (
            <button
              onClick={handleDownloadAll}
              disabled={busy}
              className="bg-gold-400 text-charcoal-600 hover:bg-gold-300 flex cursor-pointer items-center gap-1.5 rounded px-3 py-1.5 text-xs font-medium transition-colors disabled:pointer-events-none disabled:opacity-40"
            >
              <Download size={13} strokeWidth={2} />
              Download All
            </button>
          )}
        </div>
      </div>

      <div className="flex-1 overflow-y-auto p-4">
        {loading ? (
          <div className="flex h-32 items-center justify-center">
            <span className="text-ink-muted text-sm">Loading skins...</span>
          </div>
        ) : error ? (
          <div className="flex h-32 flex-col items-center justify-center gap-1">
            <span className="text-error text-sm">Failed to load skin data</span>
            <span className="text-ink-muted text-xs">{error}</span>
          </div>
        ) : groups.length === 0 ? (
          <div className="flex h-32 items-center justify-center">
            <span className="text-ink-muted text-sm">No skins available</span>
          </div>
        ) : (
          <div className="skin-card-grid">
            {groups.map((group) => (
              <BrowseCard
                key={group.base.id}
                group={group}
                downloadKeyState={downloadKeyState}
                busy={busy}
                onDownloadSkin={handleDownloadSkin}
                onDownloadGroup={handleDownloadGroup}
              />
            ))}
          </div>
        )}
      </div>
    </div>
  );
}
