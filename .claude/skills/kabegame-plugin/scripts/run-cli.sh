#!/usr/bin/env bash
# 打包到 dev 插件目录 → kabegame-cli 以另一个 id 直接运行该 .kgpg，限时后取消，给出可判定的摘要。
#   run-cli.sh <plugin-id> [--release] [--id TEST_ID] [--secs N] [--out DIR] [--no-deploy] [--no-freeze-template] [--var k=v ...] [其它 plugin run 参数]
#
# 用哪个命令行：
# - 默认 dev 版：先 `deno task cli --version` 确保编好（与 `deno task dev` 同一份 debug 主程序，
#   产物 target-dev/debug/kabegame 与它旁边的 kabegame-cli），再直接运行 target-dev/debug/kabegame-cli，
#   不隔着 deno task，SIGINT 才能直达命令行进程。库在仓库内 .kabegame/debug/data，与 dev app 共用。
# - --release 或 KB_CLI_PROFILE=release：用 PATH 里随 Kabegame 安装的 kabegame-cli（系统用户数据目录）。
# 命令行没有运行时 --data 参数，数据目录只由构建决定。
#
# 1. deploy.sh 打包到 .kabegame/debug/data/plugins-directory/<id>.kgpg（dev app 也能看到这一版）
# 2. CLI `plugin run <该 .kgpg> --id <TEST_ID>`：路径模式临时运行、不安装；
#    --id（默认 <id>-test）让插件数据目录、default-configs、入库 plugin_id 与正式插件隔离。
#    默认带 --freeze-template：把这版 description.ejs 冻结进每行 metadata，测试 id 未安装，
#    dev app 详情面板也能直接渲染模板；--no-freeze-template 关掉。
#    图片落到 --out（默认临时目录）。
# 默认 60 秒后发 SIGINT：CLI 会把任务标记为 canceled，而不是留下永远 running 的任务。
# --plain 模式下任务被取消时不打印计数，所以计数从所用数据目录的 images.db 读。
set -uo pipefail

ROOT="$(git -C "$(dirname "$0")" rev-parse --show-toplevel)"
ID="${1:?用法: run-cli.sh <plugin-id> [--release] [--id TEST_ID] [--secs N] [--out DIR] [--no-deploy] [--var k=v ...]}"; shift
KGPG="$ROOT/.kabegame/debug/data/plugins-directory/$ID.kgpg"
TEST_ID="$ID-test"
SECS=60
DEPLOY=1
FREEZE=(--freeze-template)
OUT="${TMPDIR:-/tmp}"; OUT="${OUT%/}/kb-plugin-test/$ID"
PASS=()
while [ $# -gt 0 ]; do
  case "$1" in
    --id) TEST_ID="$2"; shift 2 ;;
    --secs) SECS="$2"; shift 2 ;;
    --out) OUT="$2"; shift 2 ;;
    --no-deploy) DEPLOY=0; shift ;;
    --no-freeze-template) FREEZE=(); shift ;;
    --release) KB_CLI_PROFILE=release; shift ;;
    *) PASS+=("$1"); shift ;;
  esac
done
export KB_CLI_PROFILE="${KB_CLI_PROFILE:-debug}"
if [ "$KB_CLI_PROFILE" = release ]; then
  CLI="$(command -v kabegame-cli || true)"
  # 装好的应用的数据目录：dirs::data_local_dir()/Kabegame
  case "$(uname)" in
    Darwin) DB="$HOME/Library/Application Support/Kabegame/images.db" ;;
    *) DB="${XDG_DATA_HOME:-$HOME/.local/share}/Kabegame/images.db" ;;
  esac
else
  CLI="$ROOT/target-dev/debug/kabegame-cli"
  DB="$ROOT/.kabegame/debug/data/images.db"
fi
mkdir -p "$OUT"
LOG="$OUT/run-$(date +%H%M%S).log"
MARK="$OUT/.run-start"; touch "$MARK"

if [ "$KB_CLI_PROFILE" = release ]; then
  [ -n "$CLI" ] || { echo "✗ PATH 里没有 kabegame-cli —— 请安装 Kabegame，并按 apps/docs/src/content/docs/reference/cli.md「启动与定位」把它放进 PATH" >&2; exit 1; }
else
  # 增量编译；没有要重编的约几秒。构建日志走标准错误，失败才显示。
  BUILD_LOG="$OUT/cli-build.log"
  if ! (cd "$ROOT" && deno task cli --version) >"$BUILD_LOG" 2>&1; then
    echo "✗ deno task cli 编译失败（$BUILD_LOG）：" >&2; tail -30 "$BUILD_LOG" | sed 's/^/    /' >&2; exit 1
  fi
  [ -x "$CLI" ] || { echo "✗ deno task cli 跑完了却没有 $CLI" >&2; exit 1; }
fi

if [ "$DEPLOY" = 1 ]; then "$(dirname "$0")/deploy.sh" "$ID" || exit 1; fi
[ -f "$KGPG" ] || { echo "✗ 找不到 $KGPG（去掉 --no-deploy）" >&2; exit 1; }

"$CLI" plugin run "$KGPG" --id "$TEST_ID" --plain --output-dir "$OUT" ${FREEZE[@]+"${FREEZE[@]}"} ${PASS[@]+"${PASS[@]}"} >"$LOG" 2>&1 &
PID=$!
for ((i = 0; i < SECS; i++)); do kill -0 "$PID" 2>/dev/null || break; sleep 1; done
if kill -0 "$PID" 2>/dev/null; then
  STOPPED="限时 ${SECS}s 到，已取消"
  kill -INT "$PID"
  for ((i = 0; i < 15; i++)); do kill -0 "$PID" 2>/dev/null || break; sleep 1; done
  kill -9 "$PID" 2>/dev/null
else
  STOPPED="自行结束"
fi
wait "$PID" 2>/dev/null

TASK=$(grep -o '"taskId":"[^"]*"' "$LOG" | head -1 | cut -d'"' -f4)
# 经主程序（IPC）执行时日志只有「开始执行任务（…, taskId=<uuid>）」
[ -z "$TASK" ] && TASK=$(grep -o 'taskId=[0-9a-f-]*' "$LOG" | head -1 | cut -d= -f2)
echo "── 摘要 (${ID} 以 id=${TEST_ID} 运行，${KB_CLI_PROFILE} CLI：${CLI}) ──"
echo "  运行：${STOPPED}   日志：${LOG}"
grep -m1 "^插件 " "$LOG" | sed 's/^/  /'
if grep -q "Hardening assertion\|panicked at\|SIGSEGV" "$LOG"; then
  echo "  ✗ 进程崩溃："; grep -m3 "Hardening assertion\|panicked at\|SIGSEGV" "$LOG" | sed 's/^/    /'
fi
if [ -n "$TASK" ] && [ -f "$DB" ]; then
  sqlite3 -readonly "$DB" "select '  任务：'||status||'  新下载 '||success_count||'  去重跳过 '||dedup_count||'  失败 '||failed_count||'  进度 '||progress||'%'||coalesce('  错误 '||error,'') from tasks where id='$TASK';"
else
  echo "  ✗ 任务没建起来（--var key 写错 / 配置非法 / id 不合法），日志开头："
  head -20 "$LOG" | sed 's/^/    /'
fi
echo "  日志计数：LOG $(grep -c '^   LOG' "$LOG")  WARN $(grep -c '^  WARN' "$LOG")  ERROR $(grep -c '^ ERROR' "$LOG")"
# i18n 占位警告（去重等）按 key 聚合，其余按前 90 字聚合
grep '^  WARN\|^ ERROR' "$LOG" | sed -E 's/.*"k":"([A-Za-z]+)".*/  i18n:\1/; s/^(.{0,90}).*/\1/' | sort | uniq -c | sort -rn | head -8
echo "  最后几条插件日志："
grep '^   LOG' "$LOG" | tail -4 | cut -c1-160 | sed 's/^/  /'
echo "  本次新增文件：$(find "$OUT" -type f -newer "$MARK" ! -name '*.log' | wc -l | tr -d ' ')  (${OUT})"
