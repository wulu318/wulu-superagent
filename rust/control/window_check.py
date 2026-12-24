"""Windows x64 UI regression. Uses the fake device only, never approves launch."""
import ctypes as c
import ctypes.wintypes as w
import statistics
import subprocess
import sys
import time

u = c.windll.user32
u.SetProcessDPIAware()
H = w.HWND
def fn(lib, name, result, *args):
    f = getattr(lib, name)
    f.restype, f.argtypes = result, args
    return f

find = fn(u, 'FindWindowExW', H, H, H, w.LPCWSTR, w.LPCWSTR)
owner = fn(u, 'GetWindowThreadProcessId', w.DWORD, H, c.POINTER(w.DWORD))
child = fn(u, 'GetDlgItem', H, H, c.c_int)
send = fn(u, 'SendMessageTimeoutW', c.c_ssize_t, H, w.UINT, w.WPARAM, w.LPARAM, w.UINT, w.UINT, c.POINTER(c.c_size_t))
post = fn(u, 'PostMessageW', w.BOOL, H, w.UINT, w.WPARAM, w.LPARAM)
class Memory(c.Structure):
    _fields_ = [('cb',w.DWORD),('faults',w.DWORD),('peak',c.c_size_t),('working',c.c_size_t),('rest',c.c_size_t*6)]

def memory(p):
    m=Memory()
    assert c.windll.psapi.GetProcessMemoryInfo(w.HANDLE(int(p._handle)),c.byref(m),c.sizeof(m))
    return m

def message(h,m,a=0,b=0):
    result=c.c_size_t()
    assert send(h,m,a,b,2,2500,c.byref(result))
    return result.value

def window(p,chat=False):
    for _ in range(1000):
        h=None
        while True:
            h=find(None,h,'WuluNativeChat' if chat else 'WuluTaskWindow','WULU · 离线测试' if chat else 'WULU · 测试窗口')
            if not h:
                break
            pid=w.DWORD()
            owner(h,c.byref(pid))
            if pid.value==p.pid and child(h,207 if chat else 104) and u.IsWindowVisible(H(h)):
                return h
        assert p.poll() is None, p.returncode
        time.sleep(.002)
    raise TimeoutError('window')

import ctypes as c
from ctypes import wintypes as w

def capture(h,path):
    from PIL import Image
    u,g=c.windll.user32,c.windll.gdi32
    h=w.HWND(h)
    r=w.RECT()
    u.GetClientRect(h,c.byref(r))
    width,height=r.right,r.bottom
    for f in (u.GetDC,g.CreateCompatibleDC,g.CreateCompatibleBitmap,g.SelectObject):
        f.restype=w.HANDLE
    src=w.HANDLE(u.GetDC(h))
    dc=w.HANDLE(g.CreateCompatibleDC(src))
    bmp=w.HANDLE(g.CreateCompatibleBitmap(src,width,height))
    old=w.HANDLE(g.SelectObject(dc,bmp))
    assert u.PrintWindow(h,dc,1)
    g.SelectObject(dc,old)
    raw=c.create_string_buffer(width*height*4)
    data=(c.c_int*12)(40,width,-height,1+32*65536)
    assert g.GetDIBits(dc,bmp,0,height,raw,c.byref(data),0)
    Image.frombytes("RGB",(width,height),raw.raw,"raw","BGRX").save(path)
    g.DeleteObject(bmp)
    g.DeleteDC(dc)
    u.ReleaseDC(h,src)

def run():
    start=time.perf_counter()
    p=subprocess.Popen([sys.argv[1],'--test-window'])
    try:
        h=window(p)
        def label(i):
            text=c.create_unicode_buffer(120)
            message(child(h,i),13,len(text),c.addressof(text))
            return text.value
        assert label(4)=='准备就绪'
        elapsed=(time.perf_counter()-start)*1000
        time.sleep(.15)
        idle=memory(p).working
        def click(i):
            message(child(h,i),245)
        assert [label(i) for i in range(101,105)]==['开始检查','暂停','我来接管','停止']
        click(101)
        assert label(4)=='未发现记事本窗口'
        assert post(child(h,101),256,27,0)
        for _ in range(100):
            if label(4)=='你已接管':
                break
            time.sleep(.01)
        assert label(4)=='你已接管'
        if len(sys.argv)>2:

            capture(h,sys.argv[2])
        click(105)
        for _ in range(100):
            if label(6).startswith('无法检查'):
                break
            time.sleep(.01)
        assert label(6).startswith('无法检查') and label(4)=='你已接管'
        click(101)
        for _ in range(30):
            click(102)
            assert label(4)=='已暂停'
            click(103)
            assert label(4)=='你已接管'
            click(101)
            assert label(4)=='未发现记事本窗口'
        click(104)
        assert label(4)=='任务已停止'
        peak=memory(p).peak
        message(h,16)
        assert p.wait(timeout=3)==0
        return elapsed,idle/1048576,peak/1048576
    finally:
        if p.poll() is None:
            p.kill()
            p.wait()

if __name__=='__main__':
    samples=[run() for _ in range(1 if len(sys.argv)>2 else 7)]
    print('n, medians (ready ms, idle MiB, process peak MiB)',len(samples),[round(statistics.median(a),2) for a in zip(*samples)])
