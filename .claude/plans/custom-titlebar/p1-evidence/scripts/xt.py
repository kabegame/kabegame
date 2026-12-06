"""虚拟机里的 X11 小工具（ctypes + XTest，经过 X 服务器的真实输入路径）。
用法：xt.py grabbed | key <keysym 名> | move x y | click <按钮> | down <按钮> | up <按钮> | pos | loggrabs | sleep 秒"""
import ctypes, ctypes.util, sys, time
X=ctypes.CDLL(ctypes.util.find_library("X11")); T=ctypes.CDLL(ctypes.util.find_library("Xtst"))
vp=ctypes.c_void_p
X.XOpenDisplay.restype=vp; d=X.XOpenDisplay(None)
X.XDefaultRootWindow.argtypes=[vp]; X.XDefaultRootWindow.restype=ctypes.c_ulong; root=X.XDefaultRootWindow(d)
X.XSync.argtypes=[vp,ctypes.c_int]
T.XTestFakeKeyEvent.argtypes=[vp,ctypes.c_uint,ctypes.c_int,ctypes.c_ulong]
T.XTestFakeButtonEvent.argtypes=[vp,ctypes.c_uint,ctypes.c_int,ctypes.c_ulong]
T.XTestFakeMotionEvent.argtypes=[vp,ctypes.c_int,ctypes.c_int,ctypes.c_int,ctypes.c_ulong]
X.XStringToKeysym.restype=ctypes.c_ulong
X.XKeysymToKeycode.argtypes=[vp,ctypes.c_ulong]; X.XKeysymToKeycode.restype=ctypes.c_ubyte
def grabbed():
    X.XGrabPointer.argtypes=[vp,ctypes.c_ulong,ctypes.c_int,ctypes.c_uint,ctypes.c_int,ctypes.c_int,ctypes.c_ulong,ctypes.c_ulong,ctypes.c_ulong]
    r=X.XGrabPointer(d,root,0,0,1,1,0,0,0)
    if r==0:
        X.XUngrabPointer.argtypes=[vp,ctypes.c_ulong]; X.XUngrabPointer(d,0)
    X.XSync(d,0); return r
def key(name, mods=()):
    codes=[X.XKeysymToKeycode(d,X.XStringToKeysym(m.encode())) for m in mods]
    kc=X.XKeysymToKeycode(d,X.XStringToKeysym(name.encode()))
    for c in codes: T.XTestFakeKeyEvent(d,c,1,0)
    T.XTestFakeKeyEvent(d,kc,1,0); T.XTestFakeKeyEvent(d,kc,0,0)
    for c in reversed(codes): T.XTestFakeKeyEvent(d,c,0,0)
    X.XSync(d,0)
def loggrabs():
    lo=ctypes.c_int(); hi=ctypes.c_int()
    X.XDisplayKeycodes.argtypes=[vp,ctypes.POINTER(ctypes.c_int),ctypes.POINTER(ctypes.c_int)]; X.XDisplayKeycodes(d,lo,hi)
    X.XGetKeyboardMapping.argtypes=[vp,ctypes.c_ubyte,ctypes.c_int,ctypes.POINTER(ctypes.c_int)]; X.XGetKeyboardMapping.restype=ctypes.POINTER(ctypes.c_ulong)
    per=ctypes.c_int(); m=X.XGetKeyboardMapping(d,lo.value,hi.value-lo.value+1,per)
    free=next(k for k in range(hi.value,lo.value-1,-1) if all(m[(k-lo.value)*per.value+i]==0 for i in range(per.value)))
    X.XChangeKeyboardMapping.argtypes=[vp,ctypes.c_int,ctypes.c_int,ctypes.POINTER(ctypes.c_ulong),ctypes.c_int]
    ks=(ctypes.c_ulong*per.value)(*([0x1008fe25]+[0]*(per.value-1)))
    X.XChangeKeyboardMapping(d,free,per.value,ks,1); X.XSync(d,0); time.sleep(0.3)
    T.XTestFakeKeyEvent(d,free,1,0); T.XTestFakeKeyEvent(d,free,0,0); X.XSync(d,0); time.sleep(0.4)
    z=(ctypes.c_ulong*per.value)(*([0]*per.value)); X.XChangeKeyboardMapping(d,free,per.value,z,1); X.XSync(d,0)
a=sys.argv[1:]
i=0
while i<len(a):
    c=a[i]
    if c=="grabbed": print("pointer grabbed by someone:", grabbed()==1); i+=1
    elif c=="key": 
        parts=a[i+1].split("+"); key(parts[-1],parts[:-1]); i+=2
    elif c=="move": T.XTestFakeMotionEvent(d,-1,int(a[i+1]),int(a[i+2]),0); X.XSync(d,0); i+=3
    elif c=="click": b=int(a[i+1]); T.XTestFakeButtonEvent(d,b,1,0); X.XSync(d,0); time.sleep(0.08); T.XTestFakeButtonEvent(d,b,0,0); X.XSync(d,0); i+=2
    elif c=="down": T.XTestFakeButtonEvent(d,int(a[i+1]),1,0); X.XSync(d,0); i+=2
    elif c=="up": T.XTestFakeButtonEvent(d,int(a[i+1]),0,0); X.XSync(d,0); i+=2
    elif c=="sleep": time.sleep(float(a[i+1])); i+=2
    elif c=="loggrabs": loggrabs(); i+=1
    elif c=="pos":
        X.XQueryPointer.argtypes=[vp,ctypes.c_ulong]+[ctypes.c_void_p]*7
        r=ctypes.c_ulong(); ch=ctypes.c_ulong(); rx=ctypes.c_int(); ry=ctypes.c_int(); wx=ctypes.c_int(); wy=ctypes.c_int(); mk=ctypes.c_uint()
        X.XQueryPointer(d,root,ctypes.byref(r),ctypes.byref(ch),ctypes.byref(rx),ctypes.byref(ry),ctypes.byref(wx),ctypes.byref(wy),ctypes.byref(mk)); print("pointer",rx.value,ry.value,"mask",hex(mk.value)); i+=1
    else: raise SystemExit("unknown "+c)
