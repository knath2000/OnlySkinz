import { expect, test } from "vitest";
import { describeFailures } from "./downloads";

test("says nothing when every skin downloaded", () => {
  expect(describeFailures({ downloaded: 3, failed: [] })).toBeNull();
});

test("names the skins that failed", () => {
  expect(describeFailures({ downloaded: 8, failed: ["Blood Moon Aatrox", "K/DA Kai'Sa"] })).toBe(
    "2 of 10 skins could not be downloaded: Blood Moon Aatrox, K/DA Kai'Sa."
  );
});

test("shortens a long list of failures", () => {
  expect(describeFailures({ downloaded: 0, failed: ["A", "B", "C", "D", "E"] })).toBe(
    "5 of 5 skins could not be downloaded: A, B, C and 2 more."
  );
});
