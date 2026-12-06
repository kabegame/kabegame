. "$(dirname "$0")/x11env.sh"
echo "GNOME $(gnome-shell --version 2>/dev/null) session=$XDG_SESSION_TYPE"
xdpyinfo | grep -E "dimensions|resolution" ; xprop -root _NET_SUPPORTED | tr ',' '\n' | grep -c "_GTK_FRAME_EXTENTS" | sed 's/^/WM supports _GTK_FRAME_EXTENTS: /'
xprop -root _NET_WM_CM_S0 2>/dev/null | head -1; xprop -root | grep -i "COMPOSIT" | head -2
echo "state: $(st)"; wco
for w in $(xprop -root _NET_CLIENT_LIST | grep -o '0x[0-9a-f]*'); do n=$(xprop -id $w WM_CLASS 2>/dev/null); case "$n" in *abegame*) echo "window $w $n"; xprop -id $w _NET_FRAME_EXTENTS _GTK_FRAME_EXTENTS _MOTIF_WM_HINTS _NET_WM_STATE _NET_WM_OPAQUE_REGION 2>/dev/null | cut -c1-160; xwininfo -id $w | grep -E "Absolute|Width|Height|Depth|Visual Class"; xprop -id $w WM_NAME | cut -c1-80;; esac; done
gsettings get org.gnome.desktop.wm.preferences button-layout
