import { useState } from "react";
import {
  splashUrl,
  loadingArtUrl,
  findChampionByName,
  championAvatar,
} from "../hooks/useChampions";
import { lookupSplashNum } from "../hooks/useSkinData";

function NoPreview() {
  return (
    <div className="bg-charcoal-600 flex h-full w-full items-center justify-center">
      <span className="text-ink-muted text-[11px] select-none">No preview</span>
    </div>
  );
}

/** Portrait skin art. Falls back to the splash art, then to a placeholder. */
export function SkinArt({ championId, num }: { championId: string; num: number }) {
  const sources = [loadingArtUrl(championId, num), splashUrl(championId, num)];
  const [attempt, setAttempt] = useState(0);
  const [loaded, setLoaded] = useState(false);

  if (attempt >= sources.length) return <NoPreview />;

  return (
    <>
      {!loaded && (
        <div className="from-charcoal-600 via-charcoal-400 to-charcoal-600 animate-shimmer absolute inset-0 bg-linear-to-r bg-size-[200%_100%]" />
      )}
      <img
        src={sources[attempt]}
        alt=""
        className={[
          "h-full w-full object-cover object-[center_20%] motion-safe:transition-transform motion-safe:duration-300 motion-safe:group-hover:scale-105",
          loaded ? "opacity-100" : "opacity-0",
        ].join(" ")}
        loading="lazy"
        draggable={false}
        onLoad={() => setLoaded(true)}
        onError={() => setAttempt((n) => n + 1)}
      />
    </>
  );
}

/** Skin art looked up by name, for skins known only from the downloads list. */
export function SkinThumb({ championName, skinName }: { championName: string; skinName: string }) {
  const champ = findChampionByName(championName);
  const num = lookupSplashNum(skinName);

  if (!champ || num === null) return <NoPreview />;
  return <SkinArt key={`${champ.id}_${num}`} championId={champ.id} num={num} />;
}

export function ChampAvatar({ championName }: { championName: string }) {
  const [failed, setFailed] = useState(false);
  const champ = findChampionByName(championName);

  if (!champ || failed) {
    return (
      <div className="bg-charcoal-500 text-ink-muted flex h-8 w-8 items-center justify-center rounded text-[10px]">
        {championName.charAt(0)}
      </div>
    );
  }

  return (
    <img
      src={championAvatar(champ.id)}
      alt={championName}
      className="h-8 w-8 rounded object-cover"
      draggable={false}
      onError={() => setFailed(true)}
    />
  );
}
