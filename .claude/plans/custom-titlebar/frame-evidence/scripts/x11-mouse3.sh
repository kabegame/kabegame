. "$(dirname "$0")/x11env.sh"
OUT=/home/cm/code/kabegame/.claude/plans/custom-titlebar/frame-evidence
show; W=$(kwin); echo "geo: $(geo)"; python3 "$(dirname "$0")/shape.py" $W
read VX VY VW VH <<<"$(vis)"
echo "== F 点下方阴影较远处 (y+H+22)：应落到下面的窗口，主窗口失去激活"; echo "  点之前活动窗口: $(xprop -root _NET_ACTIVE_WINDOW | grep -o '0x[0-9a-f]*')  主窗口: $W"
xt move $((VX+300)) $((VY+VH+22)) sleep 0.3 click 1 sleep 0.8; echo "  点之后活动窗口: $(xprop -root _NET_ACTIVE_WINDOW | grep -o '0x[0-9a-f]*')"; sleep 0.3; scrot -o "$OUT/x11-05-inactive.png"
show
echo "== I 平铺到左半屏（Super+Left）"; xt key Super_L+Left sleep 1.5; echo "  state: $(st)"; echo "  geo: $(geo)"; xprop -id $W _NET_WM_STATE _GTK_EDGE_CONSTRAINTS 2>/dev/null | cut -c1-140; wco; scrot -o "$OUT/x11-06-tiled-left.png"
read TX TY TW TH <<<"$(vis)"
echo "== I2 平铺时从右侧内缘 (x+W-2) 向右拖 +60：缩放带在页面边缘里"; drag $((TX+TW-2)) $((TY+400)) 60 0; echo "  可见窗口: $(vis)"
echo "== I3 取消平铺（Super+Down）"; xt key Super_L+Down sleep 1.5; echo "  state: $(st)"; echo "  geo: $(geo)"
echo "== L 按钮在左边（改 button-layout，再改回）"; orig=$(gsettings get org.gnome.desktop.wm.preferences button-layout | tr -d "'"); echo "  原值: $orig  GTK: $(python3 -c 'import gi; gi.require_version("Gtk","3.0"); from gi.repository import Gtk; print(Gtk.Settings.get_default().props.gtk_decoration_layout)' 2>/dev/null)"
gsettings set org.gnome.desktop.wm.preferences button-layout 'close,minimize,maximize:'; sleep 3; wco; scrot -o "$OUT/x11-07-buttons-left.png"
read VX VY VW VH <<<"$(vis)"
echo "  点左上角第二个按钮（最小化）"; xt move $((VX+4+48)) $((VY+18)) sleep 0.3 click 1 sleep 1.3; echo "  state: $(st)"; show
gsettings set org.gnome.desktop.wm.preferences button-layout "$orig"; sleep 3; echo "  改回: $(gsettings get org.gnome.desktop.wm.preferences button-layout)"; wco
echo "state: $(st)  grab: $(xt grabbed)"
