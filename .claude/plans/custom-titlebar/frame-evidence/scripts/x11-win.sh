. "$(dirname "$0")/x11env.sh"
export DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus
echo "button-layout: $(gsettings get org.gnome.desktop.wm.preferences button-layout)"
for w in $(xprop -root _NET_CLIENT_LIST | grep -o '0x[0-9a-f]*'); do echo "$w $(xprop -id $w WM_CLASS 2>/dev/null | cut -c1-70) | $(xprop -id $w WM_NAME 2>/dev/null | cut -c1-50)"; done
W=$(for w in $(xprop -root _NET_CLIENT_LIST | grep -o '0x[0-9a-f]*'); do xprop -id $w WM_CLASS 2>/dev/null | grep -qi kabegame && echo $w; done | head -1)
echo "kabegame window: $W"
[ -n "$W" ] && { xprop -id $W _NET_FRAME_EXTENTS _GTK_FRAME_EXTENTS _MOTIF_WM_HINTS _NET_WM_STATE _NET_WM_OPAQUE_REGION 2>/dev/null | cut -c1-200; xwininfo -id $W | grep -E "Absolute|Width|Height|Depth|Visual Class"; }
echo "state: $(st)"
