import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { getChampSelectState } from "../lib/commands";
import type { ChampSelect } from "../types";

/** Champion select as last reported by the watcher in the backend. */
export function useChampSelect(): ChampSelect {
  const [state, setState] = useState<ChampSelect>({ phase: "none", lockedChampionId: null });

  useEffect(() => {
    let cancelled = false;
    let heard = false;
    const unlisten = listen<ChampSelect>("champ-select", (event) => {
      heard = true;
      if (!cancelled) setState(event.payload);
    });
    // Catch up on anything reported before the listener was in place.
    unlisten
      .then(getChampSelectState)
      .then((current) => {
        if (!cancelled && !heard) setState(current);
      })
      .catch(() => {});
    return () => {
      cancelled = true;
      unlisten.then((off) => off()).catch(() => {});
    };
  }, []);

  return state;
}
