import { useState, useEffect, useMemo } from "react";
import type { Champion } from "../types";
import { getCached, setCache, CATALOG_TTL } from "../lib/cache";
import { useCatalogVersion } from "../lib/catalog";

// Fallback when the version lookup fails; updated to the live latest at runtime.
const FALLBACK_VERSION = "16.12.1";
const VERSIONS_URL = "https://ddragon.leagueoflegends.com/api/versions.json";

const CACHE_KEY = "onlyskinz:champions_v3";
const VERSION_CACHE_KEY = "onlyskinz:ddragon_version";

let ddragonVersion = FALLBACK_VERSION;
let versionResolved: Promise<string> | null = null;

// Module-level cache so data survives component re-mounts
let championsCache: Champion[] | null = null;
// Name -> Champion index so per-avatar lookups don't scan the whole list.
let championsByName: Map<string, Champion> | null = null;

function indexChampions(list: Champion[]): void {
  const map = new Map<string, Champion>();
  for (const c of list) {
    if (!map.has(c.name)) map.set(c.name, c);
  }
  championsByName = map;
}

function ensureVersion(force = false): Promise<string> {
  if (!force && versionResolved) return versionResolved;

  const cached = force ? null : getCached<string>(VERSION_CACHE_KEY, CATALOG_TTL);
  if (cached) {
    ddragonVersion = cached;
    versionResolved = Promise.resolve(cached);
    return versionResolved;
  }

  versionResolved = fetch(VERSIONS_URL)
    .then((res) => (res.ok ? res.json() : Promise.reject()))
    .then((versions: string[]) => {
      if (versions[0]) ddragonVersion = versions[0];
      setCache(VERSION_CACHE_KEY, ddragonVersion);
      return ddragonVersion;
    })
    .catch(() => ddragonVersion);
  return versionResolved;
}

export function championAvatar(id: string): string {
  return `https://ddragon.leagueoflegends.com/cdn/${ddragonVersion}/img/champion/${id}.png`;
}

export function splashUrl(championId: string, skinNum: number): string {
  return `https://ddragon.leagueoflegends.com/cdn/img/champion/splash/${championId}_${skinNum}.jpg`;
}

/** Portrait art (308x560), the crop shown on the game's loading screen. */
export function loadingArtUrl(championId: string, skinNum: number): string {
  return `https://ddragon.leagueoflegends.com/cdn/img/champion/loading/${championId}_${skinNum}.jpg`;
}

export function ensureChampions(force = false): Promise<Champion[]> {
  if (!force && championsCache) return Promise.resolve(championsCache);

  return ensureVersion(force).then(() => {
    const cached = force ? null : getCached<Champion[]>(CACHE_KEY, CATALOG_TTL);
    if (cached) {
      championsCache = cached;
      indexChampions(cached);
      return cached;
    }

    return fetch(
      `https://ddragon.leagueoflegends.com/cdn/${ddragonVersion}/data/en_US/champion.json`
    )
      .then((res) => {
        if (!res.ok) throw new Error(`HTTP ${res.status}`);
        return res.json();
      })
      .then((json) => {
        const list: Champion[] = Object.values(json.data)
          // Skip Riot's "Classic"/Jade duplicate champions. They mirror real
          // champions but have no skins in the repo. No API flag marks them, so
          // match either signal: the reserved key block (60001+) or the id prefix.
          .filter((c: any) => parseInt(c.key, 10) < 60000 && !c.id.startsWith("Jade_"))
          .map((c: any) => ({
            id: c.id,
            key: c.key,
            name: c.name,
            title: c.title,
            tags: c.tags,
          }));
        list.sort((a, b) => a.name.localeCompare(b.name));
        championsCache = list;
        indexChampions(list);
        setCache(CACHE_KEY, list);
        return list;
      });
  });
}

export function findChampionByName(name: string): Champion | undefined {
  if (!championsByName && championsCache) indexChampions(championsCache);
  return championsByName?.get(name);
}

export function useChampions() {
  // Re-run the effect whenever the catalog is refreshed (module cache repopulated).
  const version = useCatalogVersion();
  const [champions, setChampions] = useState<Champion[]>(championsCache ?? []);
  const [loading, setLoading] = useState(!championsCache);
  const [error, setError] = useState<string | null>(null);
  const [search, setSearch] = useState("");

  useEffect(() => {
    if (championsCache) {
      setChampions(championsCache);
      setLoading(false);
      return;
    }

    setLoading(true);
    ensureChampions()
      .then((list) => setChampions(list))
      .catch((err) => setError(String(err)))
      .finally(() => setLoading(false));
  }, [version]);

  const filtered = useMemo(() => {
    if (!search.trim()) return champions;
    const q = search.toLowerCase();
    return champions.filter((c) => c.name.toLowerCase().includes(q));
  }, [champions, search]);

  return {
    champions: filtered,
    total: champions.length,
    loading,
    error,
    search,
    setSearch,
  };
}
