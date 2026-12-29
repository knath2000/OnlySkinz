import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import type { CSSProperties } from "react";
import { splashUrl } from "../hooks/useChampions";
import { stepTile, tileOffset, tileSlot } from "../lib/carousel";
import type { CarouselPosition, CarouselTile } from "../lib/carousel";
import { centeredSplashUrl, tileArtUrl } from "../lib/riotArt";
import type { Champion } from "../types";
import ChromaPopup from "./ChromaPopup";

interface SkinCarouselProps {
  champion: Champion;
  tiles: CarouselTile[];
  position: CarouselPosition;
  /** The option last used on each tile. */
  usedOptions: Record<number, number>;
  onMove: (position: CarouselPosition) => void;
}

/**
 * Skin picker modeled on the League client's champ select screen, at the same
 * sizes. The skin in the center is the one that gets applied.
 */
export default function SkinCarousel({
  champion,
  tiles,
  position,
  usedOptions,
  onMove,
}: SkinCarouselProps) {
  const [chromasOpen, setChromasOpen] = useState(false);
  const tile = tiles[position.tile];
  const option = tile.options[position.option];

  function goTo(index: number): void {
    if (index === position.tile) return;
    setChromasOpen(false);
    onMove({ tile: index, option: usedOptions[index] ?? 0 });
  }

  function chooseOption(index: number): void {
    onMove({ tile: position.tile, option: index });
  }

  const previous = stepTile(position.tile, -1, tiles.length);
  const next = stepTile(position.tile, 1, tiles.length);

  useEffect(() => {
    function onKeyDown(event: KeyboardEvent): void {
      if (event.key === "ArrowLeft") goTo(previous);
      else if (event.key === "ArrowRight") goTo(next);
      else if (event.key === "Escape" && chromasOpen) setChromasOpen(false);
      else return;
      event.preventDefault();
    }
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  });

  // Have the neighbors' splashes ready before they are needed.
  useEffect(() => {
    for (const index of [previous, next]) {
      new Image().src = centeredSplashUrl(tiles[index].artId);
    }
  }, [tiles, previous, next]);

  return (
    <section className="carousel" aria-label={`Skins for ${champion.name}`}>
      <div className="carousel-stage">
        <Splash key={champion.id} championId={champion.id} artId={tile.artId} />
      </div>
      <div className="carousel-shade" />
      <div className="carousel-stage">
        <Ring />

        <div className="carousel-controls">
          <h1 className="carousel-name" aria-live="polite">
            {option.name}
          </h1>

          <div className="carousel-pips">
            <span className="carousel-line" />
            {tiles.map((t, index) => (
              <button
                key={t.options[0].name}
                type="button"
                className="carousel-pip"
                aria-label={t.options[0].name}
                aria-current={index === position.tile}
                onClick={() => goTo(index)}
              />
            ))}
            <span className="carousel-line carousel-line-right" />
          </div>

          <div className="carousel-row">
            <Arrow
              label="Previous skin"
              disabled={previous === position.tile}
              onClick={() => goTo(previous)}
            />
            <ul className="carousel-track">
              {tiles.map((t, index) => {
                const offset = tileOffset(index, position.tile, tiles.length);
                const { left, visible } = tileSlot(offset);
                const isCenter = offset === 0;
                return (
                  <li
                    key={t.options[0].name}
                    className="carousel-tile"
                    data-center={isCenter}
                    data-hidden={!visible}
                    style={{ left: `${left}%` }}
                  >
                    <button
                      type="button"
                      className="carousel-thumb"
                      style={{ "--art": `url("${tileArtUrl(t.artId)}")` } as CSSProperties}
                      aria-label={t.options[0].name}
                      aria-current={isCenter}
                      tabIndex={visible ? 0 : -1}
                      title={t.options[0].name}
                      onClick={() => goTo(index)}
                    />
                    {isCenter && t.options.length > 1 && (
                      <button
                        type="button"
                        className="chroma-button"
                        aria-label="Chromas"
                        aria-expanded={chromasOpen}
                        title="Chromas"
                        onClick={() => setChromasOpen((open) => !open)}
                      />
                    )}
                  </li>
                );
              })}
            </ul>
            <Arrow
              right
              label="Next skin"
              disabled={next === position.tile}
              onClick={() => goTo(next)}
            />
          </div>
        </div>

        {chromasOpen && tile.options.length > 1 && (
          <ChromaPopup
            tile={tile}
            selected={position.option}
            onSelect={chooseOption}
            onClose={() => setChromasOpen(false)}
          />
        )}
      </div>
    </section>
  );
}

/** Full-window art. Each splash fades in over the last one that had loaded. */
function Splash({ championId, artId }: { championId: string; artId: number }) {
  const [failed, setFailed] = useState<ReadonlySet<string>>(new Set());
  const [loaded, setLoaded] = useState<{ latest?: string; before?: string }>({});
  const sources = [centeredSplashUrl(artId), splashUrl(championId, artId % 1000)];
  const src = sources.find((source) => !failed.has(source));
  const beneath = loaded.latest === src ? loaded.before : loaded.latest;
  const top = useRef<HTMLImageElement>(null);

  const show = useCallback((source: string) => {
    setLoaded((prev) => (prev.latest === source ? prev : { latest: source, before: prev.latest }));
  }, []);

  // Going back to the last skin reuses its image, which won't report loading again.
  useLayoutEffect(() => {
    if (src && top.current?.complete && top.current.naturalWidth > 0) show(src);
  }, [src, show]);

  return (
    <div className="carousel-splash" aria-hidden="true">
      {[beneath, src].map(
        (source) =>
          source && (
            <img
              key={source}
              ref={source === src ? top : undefined}
              src={source}
              alt=""
              draggable={false}
              data-loaded={source === beneath || source === loaded.latest}
              onLoad={() => show(source)}
              onError={() => setFailed((prev) => new Set(prev).add(source))}
            />
          )
      )}
    </div>
  );
}

/** The gold ring around the splash: two arcs a side and a slowly turning dial. */
function Ring() {
  return (
    <svg className="carousel-ring" viewBox="-332 -202 664 404" aria-hidden="true">
      <defs>
        <linearGradient
          id="ring-gold"
          gradientUnits="userSpaceOnUse"
          x1="0"
          y1="-202"
          x2="0"
          y2="202"
        >
          <stop offset="0" stopColor="#5c4520" />
          <stop offset="0.12" stopColor="#c8aa6e" />
          <stop offset="0.45" stopColor="#f0dfae" />
          <stop offset="0.72" stopColor="#c8932f" />
          <stop offset="1" stopColor="#5f4417" />
        </linearGradient>
      </defs>
      <circle className="carousel-ring-dial" r="291.5" pathLength="264" />
      <circle r="313" fill="none" stroke="url(#ring-gold)" strokeWidth="4" />
      <circle r="321" fill="none" stroke="url(#ring-gold)" strokeWidth="1.75" />
    </svg>
  );
}

function Arrow({
  label,
  right = false,
  disabled,
  onClick,
}: {
  label: string;
  right?: boolean;
  disabled: boolean;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      className="carousel-arrow"
      aria-label={label}
      disabled={disabled}
      onClick={onClick}
    >
      <svg viewBox="0 0 24 32" aria-hidden="true">
        {/* WebKit ignores a transform on the svg element itself. */}
        <path
          d="M14.5 6.5h4.5L11.5 16l7.5 9.5h-4.5L6 16z"
          transform={right ? "matrix(-1 0 0 1 24 0)" : undefined}
        />
      </svg>
    </button>
  );
}

/** Fills the page while there is nothing to pick from. */
export function SkinCarouselEmpty({ message }: { message: string }) {
  return (
    <div className="text-ink-muted flex flex-1 items-center justify-center p-8 text-center text-sm">
      {message}
    </div>
  );
}
