#!/bin/bash
# 用法：kwin_run.sh <脚本文件>；输出脚本 print 的内容（从 journal 取）
f=$(realpath "$1"); name="p1-$(date +%s%N)"
id=$(qdbus6 org.kde.KWin /Scripting org.kde.kwin.Scripting.loadScript "$f" "$name")
qdbus6 org.kde.KWin /Scripting/Script$id org.kde.kwin.Script.run >/dev/null
sleep 0.6
journalctl --user -b -o cat --since "-5s" 2>/dev/null | grep "P1KWIN" | tail -20
qdbus6 org.kde.KWin /Scripting/Script$id org.kde.kwin.Script.stop >/dev/null
qdbus6 org.kde.KWin /Scripting org.kde.kwin.Scripting.unloadScript "$name" >/dev/null
