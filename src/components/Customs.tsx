import { useState, useEffect, useCallback } from "react";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { open } from "@tauri-apps/plugin-dialog";
import { Upload, X, FileArchive, Package } from "lucide-react";
import { SkinCard, SelectedBadge, CardAction } from "./SkinCard";
import type { CustomMod } from "../types";

interface CustomsProps {
  customs: CustomMod[];
  patcherActive: boolean;
  onAdd: (path: string) => Promise<void>;
  onRemove: (name: string) => Promise<void>;
  onToggle: (name: string) => void;
}

export default function Customs({
  customs,
  patcherActive,
  onAdd,
  onRemove,
  onToggle,
}: CustomsProps) {
  const [draggingOver, setDraggingOver] = useState(false);
  const [adding, setAdding] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const handleAdd = useCallback(
    async (path: string) => {
      const fileName = path.split("/").pop() ?? path;
      setAdding(fileName);
      setError(null);
      try {
        await onAdd(path);
      } catch (e) {
        setError(String(e));
      } finally {
        setAdding(null);
      }
    },
    [onAdd]
  );

  useEffect(() => {
    let unlisten: (() => void) | null = null;

    getCurrentWebviewWindow()
      .onDragDropEvent((event) => {
        const { type } = event.payload;
        if (type === "drop") {
          setDraggingOver(false);
          if (patcherActive) return;
          const paths = (event.payload as { type: "drop"; paths: string[] }).paths;
          const zips = paths.filter((p) => {
            const lower = p.toLowerCase();
            return lower.endsWith(".zip") || lower.endsWith(".fantome");
          });
          zips.forEach(handleAdd);
        } else if (type === "leave") {
          setDraggingOver(false);
        } else {
          setDraggingOver(true);
        }
      })
      .then((fn) => {
        unlisten = fn;
      });

    return () => {
      unlisten?.();
    };
  }, [handleAdd, patcherActive]);

  async function handleBrowse() {
    if (patcherActive) return;
    const selected = await open({
      multiple: true,
      filters: [{ name: "Mod", extensions: ["zip", "fantome"] }],
    });
    if (!selected) return;
    const paths = Array.isArray(selected) ? selected : [selected];
    for (const p of paths) handleAdd(p);
  }

  const activeCount = customs.filter((c) => c.enabled).length;

  return (
    <div className="flex h-full flex-col">
      <div className="border-border flex shrink-0 items-center border-b px-4 py-3">
        <span className="text-ink-muted text-sm tabular-nums select-none">
          {customs.length} {customs.length === 1 ? "custom" : "customs"}
          {activeCount > 0 && (
            <span className="text-gold-400 ml-1.5 font-medium">{activeCount} active</span>
          )}
        </span>
      </div>

      <div
        onClick={handleBrowse}
        className={[
          "border-border mx-4 mt-4 flex flex-col items-center justify-center gap-2 rounded-lg border-2 border-dashed px-4 py-5 transition-all",
          patcherActive
            ? "cursor-default opacity-40"
            : draggingOver
              ? "border-gold-400 bg-gold-400/10 cursor-pointer"
              : "hover:border-charcoal-50/30 hover:bg-charcoal-300/30 cursor-pointer",
        ].join(" ")}
      >
        <Upload
          size={18}
          strokeWidth={1.5}
          className={draggingOver && !patcherActive ? "text-gold-400" : "text-ink-muted"}
        />
        <p
          className={`text-sm font-medium ${draggingOver && !patcherActive ? "text-gold-400" : "text-ink-secondary"}`}
        >
          {patcherActive
            ? "Stop the patcher to add mods"
            : adding
              ? `Adding ${adding}...`
              : "Drop mods here"}
        </p>
        {!patcherActive && <p className="text-ink-muted text-xs">or click to browse</p>}
      </div>

      {error && (
        <div className="bg-error/10 text-error mx-4 mt-2 rounded-md px-3 py-2 text-xs">{error}</div>
      )}

      {customs.length === 0 ? (
        <div className="flex flex-1 flex-col items-center justify-center gap-3 px-6 text-center">
          <div className="bg-charcoal-300 flex h-12 w-12 items-center justify-center rounded-full">
            <Package size={20} strokeWidth={1.5} className="text-ink-muted" />
          </div>
          <p className="text-ink-secondary text-sm">No custom mods yet</p>
        </div>
      ) : (
        <div className="flex-1 overflow-y-auto p-4">
          <div className="grid grid-cols-6 gap-3">
            {customs.map((custom) => (
              <SkinCard
                key={custom.name}
                name={custom.name}
                art={
                  <div className="from-charcoal-200 to-charcoal-500 flex h-full items-center justify-center bg-linear-to-b">
                    <FileArchive
                      size={44}
                      strokeWidth={1}
                      className={custom.enabled ? "text-gold-400/80" : "text-ink-muted/60"}
                    />
                  </div>
                }
                selected={custom.enabled}
                dimmed={patcherActive}
                onClick={() => onToggle(custom.name)}
                disabled={patcherActive}
                topRight={custom.enabled && <SelectedBadge />}
                topLeft={
                  !patcherActive && (
                    <CardAction danger label="Remove" onClick={() => onRemove(custom.name)}>
                      <X size={11} strokeWidth={2.5} />
                    </CardAction>
                  )
                }
              />
            ))}
          </div>
        </div>
      )}
    </div>
  );
}
