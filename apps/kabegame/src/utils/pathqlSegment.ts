// PathQL 路径段的反斜线转义。与 Rust 引擎 `src-tauri/pathql-rs/src/provider/where_group.rs` 的
// `escape_path_segment` / `unescape_path_segment` 同构，改一边必须同时改另一边。

/** 数据进段唯一入口：反斜线转义，与引擎 `escape_path_segment` 同构。
 * `\` → `\\`、`/` → `\/`，前导 `~` 前置 `\`；不做 percent-encode。 */
export const encodeSeg = (s: string): string => {
  let out = "";
  for (const ch of s) {
    if (ch === "\\") out += "\\\\";
    else if (ch === "/") out += "\\/";
    else out += ch;
  }
  return out.startsWith("~") ? "\\" + out : out;
};

/** encodeSeg 的逆，与引擎 `unescape_path_segment` 同构：
 * `\X` → `X`（任意 X），孤立尾部 `\` 按字面保留。 */
export const decodeSeg = (seg: string): string => {
  let out = "";
  for (let i = 0; i < seg.length; i++) {
    if (seg[i] === "\\" && i + 1 < seg.length) {
      i += 1;
    }
    out += seg[i];
  }
  return out;
};
