// Client art mirrored by CommunityDragon, by Riot's skin id. Unlike Data Dragon,
// it has the exact crops the League client uses in champ select.
const BASE =
  "https://raw.communitydragon.org/latest/plugins/rcp-be-lol-game-data/global/default/v1";

function artUrl(folder: string, skinId: number, extension: string): string {
  return `${BASE}/${folder}/${Math.floor(skinId / 1000)}/${skinId}.${extension}`;
}

/** Wide splash with the champion in the middle (1280x720). */
export function centeredSplashUrl(skinId: number): string {
  return artUrl("champion-splashes", skinId, "jpg");
}

export function tileArtUrl(skinId: number): string {
  return artUrl("champion-tiles", skinId, "jpg");
}

/** The champion's model in a chroma's colors, on a transparent background. */
export function chromaImageUrl(skinId: number): string {
  return artUrl("champion-chroma-images", skinId, "png");
}
