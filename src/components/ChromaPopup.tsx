import { useState } from "react";
import type { CSSProperties } from "react";
import { X } from "lucide-react";
import type { CarouselTile } from "../lib/carousel";
import { chromaImageUrl, tileArtUrl } from "../lib/riotArt";
import { chromaBackground } from "./SkinCard";

interface ChromaPopupProps {
  tile: CarouselTile;
  /** Index of the option in use. */
  selected: number;
  onSelect: (option: number) => void;
  onClose: () => void;
}

/** Preview and color swatches for a skin's downloaded chromas. */
export default function ChromaPopup({ tile, selected, onSelect, onClose }: ChromaPopupProps) {
  const [hovered, setHovered] = useState<number | null>(null);
  const [failed, setFailed] = useState<ReadonlySet<number>>(new Set());
  const preview = tile.options[hovered ?? selected];
  const hasPreview = preview.id !== null && !failed.has(preview.id);

  return (
    <>
      <div className="chroma-popup-backdrop" onClick={onClose} />
      <div className="chroma-popup" role="dialog" aria-label="Chromas">
        <button
          type="button"
          className="chroma-popup-close"
          onClick={onClose}
          aria-label="Close chromas"
        >
          <X size={14} strokeWidth={2} />
        </button>
        <div className="chroma-preview">
          {hasPreview ? (
            <img
              key={preview.id}
              src={chromaImageUrl(preview.id!)}
              alt=""
              draggable={false}
              onError={() => setFailed((prev) => new Set(prev).add(preview.id!))}
            />
          ) : (
            <img src={tileArtUrl(tile.artId)} alt="" draggable={false} />
          )}
          <p>{preview.name}</p>
        </div>
        <div className="chroma-swatches">
          {tile.options.map((option, index) => (
            <button
              key={option.name}
              type="button"
              className="chroma-swatch"
              aria-label={option.name}
              aria-pressed={index === selected}
              title={option.name}
              style={
                {
                  "--swatch":
                    option.colors.length > 0
                      ? chromaBackground(option.colors)
                      : "linear-gradient(135deg, #cdbe91 0% 50%, #463714 50% 100%)",
                } as CSSProperties
              }
              onClick={() => onSelect(index)}
              onMouseEnter={() => setHovered(index)}
              onMouseLeave={() => setHovered(null)}
            />
          ))}
        </div>
      </div>
    </>
  );
}
