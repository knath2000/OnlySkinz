import { invoke } from "@tauri-apps/api/core";
import type { ChampSelect, PatcherStatus, DownloadedSkin, GameUpdateStatus } from "../types";
import type { BatchDownload } from "./downloads";

export async function detectGamePath(): Promise<string | null> {
  return invoke<string | null>("detect_game_path");
}

export async function validateGamePath(path: string): Promise<string | null> {
  return invoke<string | null>("validate_game_path", { path });
}

export async function setGamePath(path: string): Promise<void> {
  return invoke("set_game_path", { path });
}

export async function getGamePath(): Promise<string | null> {
  return invoke<string | null>("get_game_path");
}

export async function getChampSelectChampion(): Promise<number | null> {
  return invoke<number | null>("get_champ_select_champion");
}

export async function getChampSelectState(): Promise<ChampSelect> {
  return invoke<ChampSelect>("get_champ_select_state");
}

export async function openCarouselWindow(): Promise<void> {
  return invoke("open_carousel_window");
}

export async function closeCarouselWindow(): Promise<void> {
  return invoke("close_carousel_window");
}

export async function raiseWindow(): Promise<void> {
  return invoke("raise_window");
}

export async function applySkins(zipPaths: string[]): Promise<void> {
  return invoke("apply_skins", { zipPaths });
}

export async function testInjector(mode: string): Promise<void> {
  return invoke("test_injector", { mode });
}

export async function stopPatcher(): Promise<void> {
  return invoke("stop_patcher");
}

export async function getPatcherStatus(): Promise<PatcherStatus> {
  return invoke<PatcherStatus>("get_patcher_status");
}

export async function isAutostartEnabled(): Promise<boolean> {
  return invoke<boolean>("is_autostart_enabled");
}

export async function setAutostart(enabled: boolean): Promise<void> {
  return invoke("set_autostart", { enabled });
}

export async function getGameUpdateStatus(): Promise<GameUpdateStatus> {
  return invoke<GameUpdateStatus>("get_game_update_status");
}

export async function downloadSkin(
  url: string,
  championName: string,
  skinName: string
): Promise<string> {
  return invoke<string>("download_skin", { url, championName, skinName });
}

export async function downloadMultipleSkins(
  items: { url: string; championName: string; skinName: string }[]
): Promise<BatchDownload> {
  return invoke<BatchDownload>("download_multiple_skins", { items });
}

export async function listDownloadedSkins(): Promise<DownloadedSkin[]> {
  return invoke<DownloadedSkin[]>("list_downloaded_skins");
}

export async function deleteDownloadedSkin(championName: string, skinName: string): Promise<void> {
  return invoke("delete_downloaded_skin", { championName, skinName });
}

export async function getSkinsDirSize(): Promise<number> {
  return invoke<number>("get_skins_dir_size");
}

export async function clearAllSkins(): Promise<void> {
  return invoke("clear_all_skins");
}

export async function getWorkDirSize(): Promise<number> {
  return invoke<number>("get_work_dir_size");
}

export async function clearWorkDir(): Promise<void> {
  return invoke("clear_work_dir");
}

export async function importCustom(srcPath: string, name: string): Promise<{ name: string; file_path: string }> {
  return invoke("import_custom", { srcPath, name });
}

export async function listCustoms(): Promise<{ name: string; file_path: string }[]> {
  return invoke("list_customs");
}

export async function removeCustom(name: string): Promise<void> {
  return invoke("remove_custom", { name });
}

export async function clearAllCustoms(): Promise<void> {
  return invoke("clear_all_customs");
}

export async function getCustomsDirSize(): Promise<number> {
  return invoke("get_customs_dir_size");
}
