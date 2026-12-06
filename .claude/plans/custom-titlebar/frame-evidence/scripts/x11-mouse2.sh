. "$(dirname "$0")/x11env.sh"
OUT=/home/cm/code/kabegame/.claude/plans/custom-titlebar/frame-evidence
shot(){ xwd -root -silent | convert xwd:- "$OUT/$1" 2>/dev/null || scrot -o "$OUT/$1"; }
show; read VX VY VW VH <<<"$(vis)"; echo "可见窗口: $VX $VY $VW $VH"; wco
shot x11-01-restored.png
echo "== G0 悬停关闭按钮后截图"; xt move $((VX+VW-20)) $((VY+18)) sleep 0.6; shot x11-02-hover-close.png
echo "== G1 点最大化按钮"; xt move $((VX+VW-52)) $((VY+18)) sleep 0.3 click 1 sleep 1.3; echo "  state: $(st)"; echo "  geo: $(geo)"; wco; shot x11-03-maximized.png
read MX MY MW MH <<<"$(vis)"
echo "== G2 点还原按钮（最大化后的同一位置）"; xt move $((MX+MW-52)) $((MY+18)) sleep 0.3 click 1 sleep 1.3; echo "  state: $(st)"; echo "  可见窗口: $(vis)"
read VX VY VW VH <<<"$(vis)"
echo "== G3 点最小化按钮"; xt move $((VX+VW-84)) $((VY+18)) sleep 0.3 click 1 sleep 1.3; echo "  state: $(st)"; show; echo "  恢复后: $(st)"
read VX VY VW VH <<<"$(vis)"
echo "== G4 点关闭按钮"; xt move $((VX+VW-20)) $((VY+18)) sleep 0.3 click 1 sleep 1.5; echo "  state: $(st)"; show; echo "  恢复后: $(st)"
read VX VY VW VH <<<"$(vis)"
echo "== G5 在最小化按钮上右键（应弹窗口菜单）"; xt move $((VX+VW-84)) $((VY+18)) sleep 0.3 click 3 sleep 1.0; shot x11-04-button-context-menu.png; xt key Escape sleep 0.6 grabbed pos; echo "  state: $(st)"
echo "== H1 双击标题栏"; xt move $((VX+300)) $((VY+18)) sleep 0.2 click 1 sleep 0.08 click 1 sleep 1.3; echo "  state: $(st)"
read MX MY MW MH <<<"$(vis)"; xt move $((MX+300)) $((MY+18)) sleep 0.2 click 1 sleep 0.08 click 1 sleep 1.3; echo "  再双击: $(st)"
read VX VY VW VH <<<"$(vis)"
echo "== H2 右键标题栏 → 菜单 → 点应用内容关掉 → 再点一次内容"; xt move $((VX+300)) $((VY+18)) sleep 0.2 click 3 sleep 1.0 move $((VX+600)) $((VY+500)) sleep 0.3 click 1 sleep 0.8 grabbed; xt move $((VX+610)) $((VY+510)) sleep 0.2 click 1 sleep 0.5 grabbed pos
echo "state: $(st)"
