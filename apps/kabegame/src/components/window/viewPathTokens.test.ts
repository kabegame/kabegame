import { describe, expect, it } from "vitest";
import { viewPathTokens } from "./viewPathTokens";

describe("viewPathTokens", () => {
  it("斜杠单独成段，协议前缀整体用浅色", () => {
    expect(viewPathTokens("images://gallery/hide/sort/by-time")).toEqual([
      { text: "images:", dim: true, slash: false },
      { text: "//", dim: true, slash: true },
      { text: "gallery", dim: true, slash: false },
      { text: "/", dim: true, slash: true },
      { text: "hide", dim: false, slash: false },
      { text: "/", dim: true, slash: true },
      { text: "sort", dim: false, slash: false },
      { text: "/", dim: true, slash: true },
      { text: "by-time", dim: false, slash: false },
    ]);
  });

  it("各段连起来就是原串", () => {
    for (const path of [
      "images://gallery/hide/album/3f2a9c1e/sort/by-album-order/_kb_desc",
      "images://gallery",
      "images://gallery/",
      "albums://all",
      "",
    ]) {
      expect(
        viewPathTokens(path)
          .map((token) => token.text)
          .join(""),
      ).toBe(path);
    }
  });

  it("不是画廊前缀时只有斜杠用浅色", () => {
    expect(
      viewPathTokens("albums://all")
        .filter((token) => token.dim)
        .map((token) => token.text),
    ).toEqual(["//"]);
  });

  it("名字以 gallery 开头的段不算前缀", () => {
    const tokens = viewPathTokens("images://gallery/gallery-like");
    expect(tokens[tokens.length - 1]).toEqual({ text: "gallery-like", dim: false, slash: false });
  });
});
