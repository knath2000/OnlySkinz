import { expect, test } from "vitest";
import { favoriteKey, parseFavoriteKey } from "./favorites";

test("a favorite survives a round trip when the skin name contains a slash", () => {
  expect(parseFavoriteKey(favoriteKey("Kai'Sa", "K/DA Kai'Sa"))).toEqual({
    championName: "Kai'Sa",
    skinName: "K/DA Kai'Sa",
  });
});
