"""不按任何鼠标键，由外部客户端替主窗口发 _GTK_SHOW_WINDOW_MENU（对照组：没有客户端抓着指针时窗口菜单是否正常）。"""
import ctypes, ctypes.util, subprocess, sys, re
pid=sys.argv[1]; x=int(sys.argv[2]); y=int(sys.argv[3])
ids=re.findall(r"0x[0-9a-f]+", subprocess.run(["xprop","-root","_NET_CLIENT_LIST"],capture_output=True,text=True).stdout)
win=None
for w in ids:
    out=subprocess.run(["xprop","-id",w,"_NET_WM_PID","WM_NAME"],capture_output=True,text=True).stdout
    if re.search(r"_NET_WM_PID\(CARDINAL\) = %s\b"%pid,out) and "Kabegame" in out: win=int(w,16); print("window",w,out.strip().replace("\n"," | "))
X=ctypes.CDLL(ctypes.util.find_library("X11")); vp=ctypes.c_void_p
X.XOpenDisplay.restype=vp; d=X.XOpenDisplay(None)
X.XDefaultRootWindow.argtypes=[vp]; X.XDefaultRootWindow.restype=ctypes.c_ulong; root=X.XDefaultRootWindow(d)
X.XInternAtom.argtypes=[vp,ctypes.c_char_p,ctypes.c_int]; X.XInternAtom.restype=ctypes.c_ulong
class CM(ctypes.Structure):
    _fields_=[("type",ctypes.c_int),("serial",ctypes.c_ulong),("send_event",ctypes.c_int),("display",vp),("window",ctypes.c_ulong),("message_type",ctypes.c_ulong),("format",ctypes.c_int),("l",ctypes.c_long*5)]
class EV(ctypes.Union):
    _fields_=[("cm",CM),("pad",ctypes.c_long*24)]
e=EV(); e.cm.type=33; e.cm.window=win; e.cm.message_type=X.XInternAtom(d,b"_GTK_SHOW_WINDOW_MENU",0); e.cm.format=32
e.cm.l[0]=0; e.cm.l[1]=x; e.cm.l[2]=y
X.XSendEvent.argtypes=[vp,ctypes.c_ulong,ctypes.c_int,ctypes.c_long,ctypes.POINTER(EV)]
print("sent",X.XSendEvent(d,root,0,(1<<20)|(1<<19),ctypes.byref(e)))
X.XSync.argtypes=[vp,ctypes.c_int]; X.XSync(d,0)
