import { describe, expect, it } from "vitest";
import { decodeSeg, encodeSeg } from "./pathqlSegment";

const raw = String.raw;

describe("encodeSeg / decodeSeg", () => {
  // 前 8 行照 src-tauri/pathql-rs 里 escape_path_segment / unescape_path_segment 的测试用例
  it.each([
    ["~any", raw`\~any`],
    ["a/b", raw`a\/b`],
    [raw`a\b`, raw`a\\b`],
    ["~a/b", raw`\~a\/b`],
    ["pixiv", "pixiv"],
    ["100%", "100%"],
    ["~~", raw`\~~`],
    ["~weird", raw`\~weird`],
    // 只有开头的 ~ 转义
    ["a~b", "a~b"],
    ["a/~b", raw`a\/~b`],
    // 已经以反斜线开头的 ~ 不在段首
    [raw`\~any`, raw`\\~any`],
    // 尾部反斜线
    ["a\\", raw`a\\`],
    // 百分号序列、中文与代理对原样
    ["%E7%94%BB", "%E7%94%BB"],
    ["画册/收藏", raw`画册\/收藏`],
    ["画册", "画册"],
    ["😀", "😀"],
    ["", ""],
  ])("%j ⇄ %j", (literal, escaped) => {
    expect(encodeSeg(literal)).toBe(escaped);
    expect(decodeSeg(escaped)).toBe(literal);
  });
});

describe("decodeSeg", () => {
  it("孤立尾部反斜线按字面保留", () => {
    expect(decodeSeg("a\\")).toBe("a\\");
    expect(decodeSeg("\\")).toBe("\\");
  });

  it("反斜线后跟任意字符都还原成该字符", () => {
    expect(decodeSeg(raw`a\%2F`)).toBe("a%2F");
    expect(decodeSeg(raw`\画`)).toBe("画");
    expect(decodeSeg(raw`\😀`)).toBe("😀");
  });
});
