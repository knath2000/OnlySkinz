import type { MouseEvent, ReactNode } from "react";
import { Check, Loader2 } from "lucide-react";

/** Chroma colors as a CSS background: one flat color, or two split diagonally. */
export function chromaBackground(colors: string[]): string {
  const [c1, c2] = colors;
  if (!c1) return "var(--color-charcoal-300)";
  return c2 ? `linear-gradient(135deg, ${c1} 0% 50%, ${c2} 50% 100%)` : c1;
}

interface SkinCardProps {
  name: string;
  /** Portrait art, or whatever stands in for it. */
  art: ReactNode;
  /** Small line above the name, e.g. the champion. */
  eyebrow?: string;
  /** Shown right before the name, e.g. the swatch of a chroma. */
  nameIcon?: ReactNode;
  /** Short state shown over the art, e.g. "Not available". */
  notice?: string;
  selected?: boolean;
  dimmed?: boolean;
  title?: string;
  /** Makes the whole card a toggle button. */
  onClick?: () => void;
  disabled?: boolean;
  topLeft?: ReactNode;
  topRight?: ReactNode;
  /** Sits at the bottom right of the art. */
  artCorner?: ReactNode;
  /** Extra footer content under the name, e.g. chroma swatches. */
  children?: ReactNode;
}

/**
 * Framed portrait card modeled on the League shop. The toggle button covers the
 * card from behind, so corner actions and swatches are its siblings and a click
 * on them never reaches it.
 */
export function SkinCard({
  name,
  art,
  eyebrow,
  nameIcon,
  notice,
  selected = false,
  dimmed = false,
  title,
  onClick,
  disabled = false,
  topLeft,
  topRight,
  artCorner,
  children,
}: SkinCardProps) {
  return (
    <div className="skin-card group" data-selected={selected} data-dimmed={dimmed}>
      <div className="skin-card-frame">
        <div className="skin-card-body">
          <div className="skin-card-art">
            <div className="skin-card-image">{art}</div>
            {notice && <span className="skin-card-notice">{notice}</span>}
          </div>

          <div className="skin-card-footer">
            {eyebrow && (
              <p className="text-ink-secondary w-full truncate text-[10px] leading-tight">
                {eyebrow}
              </p>
            )}
            <p className="skin-card-name">
              {nameIcon}
              {name}
            </p>
            {children}
          </div>

          {onClick && (
            <button
              type="button"
              className="skin-card-hit"
              onClick={onClick}
              disabled={disabled}
              aria-pressed={selected}
              aria-label={eyebrow ? `${name}, ${eyebrow}` : name}
              title={title ?? name}
            />
          )}

          {topLeft && <div className="absolute top-1.5 left-1.5 z-20">{topLeft}</div>}
          {topRight && <div className="absolute top-1.5 right-1.5 z-20">{topRight}</div>}
          {artCorner && <div className="skin-card-art-corner">{artCorner}</div>}
        </div>
      </div>
      {selected && <span className="skin-card-gem" aria-hidden="true" />}
    </div>
  );
}

/** Check badge for the top-right corner of a selected card. */
export function SelectedBadge() {
  return (
    <span className="bg-gold-400 pointer-events-none flex h-4.5 w-4.5 items-center justify-center rounded-full border border-white/30 shadow-sm">
      <Check size={10} strokeWidth={3} className="text-charcoal-600" />
    </span>
  );
}

/** Round icon button for a card corner. */
export function CardAction({
  label,
  onClick,
  danger = false,
  children,
}: {
  label: string;
  onClick: () => void;
  danger?: boolean;
  children: ReactNode;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      title={label}
      aria-label={label}
      className={[
        "bg-charcoal-600/85 focus-visible:outline-gold-200 flex h-5 w-5 cursor-pointer items-center justify-center rounded-full text-white/80 shadow transition-colors hover:text-white focus-visible:outline-2",
        danger ? "hover:bg-error" : "hover:bg-charcoal-100",
      ].join(" ")}
    >
      {children}
    </button>
  );
}

/** Small color marker for places where the chroma itself isn't clickable. */
export function ChromaDot({ colors }: { colors: string[] }) {
  return (
    <span
      className="mr-1 inline-block h-2.5 w-2.5 rounded-sm align-[-1px] ring-1 ring-white/40"
      style={{ background: chromaBackground(colors) }}
    />
  );
}

interface ChromaSwatchProps {
  /** Full label, used as tooltip and accessible name. */
  label: string;
  colors: string[];
  selected?: boolean;
  /** Marks it as downloaded with a corner badge. */
  checked?: boolean;
  loading?: boolean;
  dimmed?: boolean;
  /** Omit for a swatch that can't be clicked right now; it keeps its tooltip. */
  onClick?: () => void;
  onContextMenu?: (e: MouseEvent) => void;
}

export function ChromaSwatch({
  label,
  colors,
  selected,
  checked = false,
  loading = false,
  dimmed = false,
  onClick,
  onContextMenu,
}: ChromaSwatchProps) {
  return (
    <button
      type="button"
      title={label}
      aria-label={label}
      aria-pressed={selected}
      aria-disabled={!onClick}
      onClick={onClick}
      onContextMenu={onContextMenu}
      className={[
        "ring-offset-charcoal-600 focus-visible:outline-gold-200 relative z-20 flex h-4.5 w-4.5 shrink-0 items-center justify-center rounded-sm transition-shadow focus-visible:outline-2 focus-visible:outline-offset-2",
        onClick ? "cursor-pointer" : "cursor-default",
        selected
          ? "ring-gold-300 ring-2 ring-offset-1"
          : onClick
            ? "ring-1 ring-white/25 hover:ring-white/70"
            : "ring-1 ring-white/25",
        dimmed && "opacity-30",
      ]
        .filter(Boolean)
        .join(" ")}
      style={{ background: chromaBackground(colors) }}
    >
      {(loading || selected) && (
        <span className="flex h-3 w-3 items-center justify-center rounded-full bg-black/65 text-white">
          {loading ? (
            <Loader2 size={9} strokeWidth={3} className="animate-spin" />
          ) : (
            <Check size={8} strokeWidth={3.5} />
          )}
        </span>
      )}
      {checked && (
        <span className="bg-success absolute -right-0.5 -bottom-0.5 flex h-2.5 w-2.5 items-center justify-center rounded-full ring-1 ring-black/70">
          <Check size={7} strokeWidth={4} className="text-white" />
        </span>
      )}
    </button>
  );
}
