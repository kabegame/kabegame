#!/usr/bin/env bash
# 构建并打包插件到 dev 插件目录。
#   deploy.sh <plugin-id>
# 产物：.kabegame/debug/data/plugins-directory/<id>.kgpg
#   - dev app 直接读这个目录（app-run.ts 会 refresh_plugins）
#   - run-cli.sh 从这里取 .kgpg，import 到生产目录后再 plugin run
#
# 走 src-crawler-plugins/package-plugin.ts：它先构建 plugin-sdk（dist 过期时）与插件的
# scripts.build，再打包，不需要编译任何 cargo 产物。
set -euo pipefail

ROOT="$(git -C "$(dirname "$0")" rev-parse --show-toplevel)"
ID="${1:?用法: deploy.sh <plugin-id>}"
DEST_DIR="$ROOT/.kabegame/debug/data/plugins-directory"

# 插件目录为 plugins/kabegame-plugin-<id>/（旧命名 plugins/<id>/ 仍兼容）
PLUGIN_DIR="$ROOT/src-crawler-plugins/plugins/kabegame-plugin-$ID"
[ -d "$PLUGIN_DIR" ] || PLUGIN_DIR="$ROOT/src-crawler-plugins/plugins/$ID"
[ -d "$PLUGIN_DIR" ] || { echo "✗ 插件目录不存在: src-crawler-plugins/plugins/kabegame-plugin-$ID" >&2; exit 1; }

# mtime：GNU stat 用 -c %Y，BSD/macOS 用 -f %m
mtime() { stat -c %Y "$1" 2>/dev/null || stat -f %m "$1" 2>/dev/null || echo 0; }
before=$(mtime "$DEST_DIR/$ID.kgpg")
deno task --cwd "$ROOT/src-crawler-plugins" package "$ID" --out-dir "$DEST_DIR" 2>&1 | grep -E "✅|❌|rror" || true
after=$(mtime "$DEST_DIR/$ID.kgpg")
[ "$after" != "$before" ] || { echo "✗ 打包失败（.kgpg 未更新），去掉 grep 重跑看完整输出" >&2; exit 1; }
echo "✓ 已打包 → $DEST_DIR/$ID.kgpg"
