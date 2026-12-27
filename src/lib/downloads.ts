/** What a batch download did. Mirrors `BatchDownload` in skins.rs. */
export interface BatchDownload {
  downloaded: number;
  /** Names of the skins that did not download. */
  failed: string[];
}

const NAMES_SHOWN = 3;

/** The message to show after a batch, or null when every skin downloaded. */
export function describeFailures({ downloaded, failed }: BatchDownload): string | null {
  if (failed.length === 0) return null;
  const total = downloaded + failed.length;
  const names = failed.slice(0, NAMES_SHOWN).join(", ");
  const more = failed.length > NAMES_SHOWN ? ` and ${failed.length - NAMES_SHOWN} more` : "";
  return `${failed.length} of ${total} skins could not be downloaded: ${names}${more}.`;
}
