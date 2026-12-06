/** 标题栏里视图路径的一小段：`dim` 的用浅色（协议前缀与斜杠），`slash` 是分隔符。 */
export interface ViewPathToken {
  text: string;
  dim: boolean;
  slash: boolean;
}

const GALLERY_PREFIX = "images://gallery/";

/**
 * 把完整视图路径（`viewRotationPath()` 的结果）切成显示用的小段：斜杠单独成段；`images://gallery/` 这段前缀整体用浅色。
 * 各段的 `text` 按顺序连起来就是原串（选中文字复制出来的与复制按钮给的一样）。
 *
 * @example
 * ```ts
 * viewPathTokens("images://gallery/hide/sort/by-time").map((token) => token.text);
 * // ["images:", "//", "gallery", "/", "hide", "/", "sort", "/", "by-time"]
 * ```
 */
export function viewPathTokens(path: string): ViewPathToken[] {
  const prefixLength = path.startsWith(GALLERY_PREFIX) ? GALLERY_PREFIX.length : 0;
  const tokens: ViewPathToken[] = [];
  let offset = 0;
  for (const text of path.split(/(\/+)/)) {
    if (!text) continue;
    const slash = text.startsWith("/");
    tokens.push({ text, slash, dim: slash || offset < prefixLength });
    offset += text.length;
  }
  return tokens;
}
