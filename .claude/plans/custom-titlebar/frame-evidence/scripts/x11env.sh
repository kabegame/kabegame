# 虚拟机（GNOME Xorg）里的公共环境：source 它。st 读窗口状态，wco 读原生按钮占位，xt 是 XTest 输入。
export LC_ALL=C DISPLAY=:1 XAUTHORITY=/run/user/1000/gdm/Xauthority
B=localhost:1420/__kabegame_dev
SC=/home/cm/code/kabegame/.claude/plans/custom-titlebar/p1-evidence/scripts
ev(){ python3 -c 'import json,sys; print(json.dumps({"target":"main","expression":sys.argv[1],"timeoutMs":15000}))' "$1" | curl -s --noproxy "*" --max-time 25 -H 'content-type: application/json' -d @- $B/eval | python3 -c 'import json,sys; d=json.load(sys.stdin); print(d.get("value", d))'; }
# 输出：screenX screenY innerW innerH outerW outerH max min visible fullscreen rounded-border
st(){ ev '(async()=>{const i=(c)=>window.__TAURI_INTERNALS__.invoke("plugin:window|"+c,{label:"main"});const [a,b,m,n,v,f]=await Promise.all([i("inner_size"),i("outer_size"),i("is_maximized"),i("is_minimized"),i("is_visible"),i("is_fullscreen")]);const e=document.querySelector(".window-border");return [screenX,screenY,a.width,a.height,b.width,b.height,m,n,v,f,e?getComputedStyle(e).borderRadius:"none"].join(" ")})()'; }
wco(){ ev '(()=>{const w=navigator.windowControlsOverlay;const r=w.getTitlebarAreaRect();const h=document.querySelector("header.window-titlebar");return `wco visible=${w.visible} rect=${[r.x,r.y,r.width,r.height]} titlebarLogo=${!!(h&&h.querySelector("img"))} sidebarLogo=${!!document.querySelector(".app-sidebar img[alt=Logo]")} dpr=${devicePixelRatio}`})()'; }
xt(){ python3 $SC/xt.py "$@"; }
wid(){ xdotool search --onlyvisible --class kabegame 2>/dev/null | head -1 || true; }
export DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus
# 主窗口的 X 窗口 id（dev 下没有 WM_CLASS，按标题认）
kwin(){ for w in $(xprop -root _NET_CLIENT_LIST | grep -o '0x[0-9a-f]*'); do xprop -id $w WM_NAME 2>/dev/null | grep -q 'Kabegame"' && { echo $w; return; }; done; }
# X 窗口（含阴影边距）的 x y w h，以及 _GTK_FRAME_EXTENTS（左 右 上 下；没有则 0 0 0 0）
geo(){ local w=$(kwin); local g=$(xwininfo -id $w 2>/dev/null | awk '/Absolute upper-left X/{x=$NF}/Absolute upper-left Y/{y=$NF}/Width/{w=$NF}/Height/{h=$NF}END{print x,y,w,h}'); local e=$(xprop -id $w _GTK_FRAME_EXTENTS 2>/dev/null | grep -o '[0-9, ]*$' | tr -d ','); case "$e" in *[0-9]*) ;; *) e="0 0 0 0";; esac; echo "$g $e"; }
# 看得见的窗口：VX VY VW VH
vis(){ read x y w h l r t b <<<"$(geo)"; echo "$((x+l)) $((y+t)) $((w-l-r)) $((h-t-b))"; }
show(){ curl -s --noproxy "*" --max-time 15 -X POST $B/app/show-window >/dev/null; sleep 0.8; }
drag(){ # x0 y0 dx dy
  xt move $1 $2 sleep 0.3 down 1 sleep 0.15 move $(( $1 + $3/3 )) $(( $2 + $4/3 )) sleep 0.1 move $(( $1 + 2*$3/3 )) $(( $2 + 2*$4/3 )) sleep 0.1 move $(( $1 + $3 )) $(( $2 + $4 )) sleep 0.25 up 1 sleep 0.9; }
