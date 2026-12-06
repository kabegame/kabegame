"""打印一个 X 窗口的输入形状与包围形状（XShape）。用法：shape.py <窗口 id>"""
import ctypes, ctypes.util, sys
X=ctypes.CDLL(ctypes.util.find_library("X11")); E=ctypes.CDLL(ctypes.util.find_library("Xext"))
X.XOpenDisplay.restype=ctypes.c_void_p; d=X.XOpenDisplay(None)
class R(ctypes.Structure): _fields_=[("x",ctypes.c_short),("y",ctypes.c_short),("w",ctypes.c_ushort),("h",ctypes.c_ushort)]
E.XShapeGetRectangles.restype=ctypes.POINTER(R)
E.XShapeGetRectangles.argtypes=[ctypes.c_void_p,ctypes.c_ulong,ctypes.c_int,ctypes.POINTER(ctypes.c_int),ctypes.POINTER(ctypes.c_int)]
w=int(sys.argv[1],16)
for kind,name in ((2,"input"),(0,"bounding")):
    n=ctypes.c_int(); o=ctypes.c_int(); r=E.XShapeGetRectangles(d,w,kind,ctypes.byref(n),ctypes.byref(o))
    print(name, [(r[i].x,r[i].y,r[i].w,r[i].h) for i in range(n.value)])
