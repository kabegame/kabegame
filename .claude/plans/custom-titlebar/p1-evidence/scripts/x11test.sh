export LC_ALL=C DISPLAY=:1 XAUTHORITY=/run/user/1000/gdm/Xauthority
B=localhost:1420/__kabegame_dev
st(){ curl -s --noproxy "*" --max-time 10 $B/eval -d '{"target":"main","expression":"(async()=>{const i=window.__TAURI_INTERNALS__.invoke;return [screenX,screenY,outerWidth,outerHeight,await i(\"plugin:window|is_maximized\",{label:\"main\"}),await i(\"plugin:window|is_minimized\",{label:\"main\"}),await i(\"plugin:window|is_visible\",{label:\"main\"})].join(\" \")})()"}' | sed 's/.*"value":"\([^"]*\)".*/\1/'; }
xt(){ python3 /tmp/xt.py "$@"; }
read X Y W H MAX MIN VIS <<<"$(st)"; echo "初始 x=$X y=$Y w=$W h=$H max=$MAX"
WID=$(xprop -root _NET_ACTIVE_WINDOW | grep -o '0x[0-9a-f]*'); xprop -id $WID _NET_FRAME_EXTENTS _GTK_FRAME_EXTENTS _MOTIF_WM_HINTS WM_NAME 2>/dev/null | cut -c1-90
echo "== 拖动标题栏 (+120,+90)"; xt move $((X+500)) $((Y+18)) sleep 0.2 down 1 sleep 0.15 move $((X+520)) $((Y+30)) sleep 0.1 move $((X+560)) $((Y+60)) sleep 0.1 move $((X+620)) $((Y+108)) sleep 0.2 up 1 sleep 0.8 grabbed; echo "  之后 $(st)"
read X Y W H MAX MIN VIS <<<"$(st)"
echo "== 双击标题栏"; xt move $((X+500)) $((Y+18)) sleep 0.2 click 1 sleep 0.08 click 1 sleep 1.2 grabbed; echo "  之后 $(st)"
read X2 Y2 W2 H2 MAX2 r r <<<"$(st)"; xt move $((X2+500)) $((Y2+18)) sleep 0.2 click 1 sleep 0.08 click 1 sleep 1.2; echo "  再双击 $(st)"
read X Y W H MAX MIN VIS <<<"$(st)"
echo "== 拖右边缘 (+80)"; xt move $((X+W-2)) $((Y+400)) sleep 0.3 down 1 sleep 0.15 move $((X+W+30)) $((Y+400)) sleep 0.1 move $((X+W+78)) $((Y+400)) sleep 0.2 up 1 sleep 0.8 grabbed; echo "  之后 $(st)"
read X Y W H MAX MIN VIS <<<"$(st)"
echo "== 拖标题栏顶边 (-60)"; xt move $((X+500)) $((Y+1)) sleep 0.3 down 1 sleep 0.15 move $((X+500)) $((Y-30)) sleep 0.1 move $((X+500)) $((Y-59)) sleep 0.2 up 1 sleep 0.8 grabbed; echo "  之后 $(st)"
read X Y W H MAX MIN VIS <<<"$(st)"
echo "== 拖右下角 (-80,-60)"; xt move $((X+W-3)) $((Y+H-3)) sleep 0.3 down 1 sleep 0.15 move $((X+W-40)) $((Y+H-30)) sleep 0.1 move $((X+W-83)) $((Y+H-63)) sleep 0.2 up 1 sleep 0.8 grabbed; echo "  之后 $(st)"
read X Y W H MAX MIN VIS <<<"$(st)"
echo "== 点最大化按钮"; xt move $((X+W-69)) $((Y+18)) sleep 0.3 click 1 sleep 1.2; echo "  之后 $(st)"
read X2 Y2 W2 H2 r r r <<<"$(st)"; echo "== 最大化后拖标题栏往下"; xt move $((X2+500)) $((Y2+18)) sleep 0.2 down 1 sleep 0.15 move $((X2+500)) $((Y2+60)) sleep 0.1 move $((X2+520)) $((Y2+160)) sleep 0.2 up 1 sleep 1; echo "  之后 $(st)"
read X Y W H MAX MIN VIS <<<"$(st)"
echo "== 点最小化按钮"; xt move $((X+W-115)) $((Y+18)) sleep 0.3 click 1 sleep 1.2; echo "  之后 $(st)"; curl -s --noproxy "*" --max-time 15 -X POST $B/app/show-window | cut -c1-80; echo; sleep 1; echo "  恢复 $(st)"
read X Y W H MAX MIN VIS <<<"$(st)"
echo "== 点关闭按钮"; xt move $((X+W-23)) $((Y+18)) sleep 0.3 click 1 sleep 1.2; echo "  之后 $(st)"; curl -s --noproxy "*" --max-time 15 -X POST $B/app/show-window | cut -c1-80; echo; sleep 1; echo "  恢复 $(st)"; xt grabbed pos
