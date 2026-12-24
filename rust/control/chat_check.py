"""Exercise the real chat window with a deterministic offline provider."""
import ctypes as c
import statistics,subprocess,sys,time
from window_check import capture,child,memory,message,post,window,find,owner,w

def run():
    start=time.perf_counter()
    p=subprocess.Popen([sys.argv[1],'--test-chat'])
    try:
        h=window(p,True)
        def read(i):
            text=c.create_unicode_buffer(4096)
            message(child(h,i),13,len(text),c.addressof(text))
            return text.value
        def click(i):
            message(child(h,i),245)
        def wait(text):
            for _ in range(300):
                if text in read(212):
                    return
                time.sleep(.01)
            raise AssertionError(read(212))
        def write(s):
            buf=c.create_unicode_buffer(s)
            message(child(h,206),12,0,c.addressof(buf))
            assert read(206)==s
        wait('离线测试')
        elapsed=(time.perf_counter()-start)*1000
        time.sleep(.15)
        idle=memory(p).working
        if len(sys.argv)>2:
            capture(h,sys.argv[2]+'.start.png')
        click(214)
        wait('只读备份')
        assert '工作室' in read(220)
        click(220)
        wait('只读历史')
        assert '小组工作坊' in read(205)
        if len(sys.argv)>2:
            capture(h,sys.argv[2]+'.history.png')
        write('保留父会话草稿')
        click(234)
        wait('子任务 · 共 2 项')
        assert '展签校对' in read(220) and '任务输入' in read(205)
        assert 'PRIVATE' not in read(205) and '小组工作坊' not in read(205)
        assert '运行记录' in read(235)
        if len(sys.argv)>2:
            capture(h,sys.argv[2]+'.runs.png')
        click(207)
        click(229)
        wait('子任务 · 共 1 项')
        assert '清单复核' in read(220) and 'UNCOMMITTED' not in read(205)
        assert '无可核验' in read(235)
        click(234)
        wait('已返回原对话')
        assert '小组工作坊' in read(205) and not read(235)
        assert read(206)=='保留父会话草稿'
        write('')
        message(child(h,205),0xb1,2,8)
        click(218)
        assert '帮我安排' in read(206)
        write('')
        query=c.create_unicode_buffer('春季')
        message(child(h,219),12,0,c.addressof(query))
        click(230)
        wait('1 个对话')
        assert '春季' in read(220) and not read(221)
        click(220)
        wait('只读历史')
        assert '封面' in read(205) and '工作坊' not in read(205)
        def search(value, button=230):
            buf=c.create_unicode_buffer(value)
            message(child(h,219),12,0,c.addressof(buf))
            click(button)
        search('隐藏工具内容',231)
        wait('0 个对话')
        assert not read(220)
        search('访谈记录 102')
        wait('1 个对话')
        click(220)
        wait('第 1 页')
        assert '记录 102' in read(205) and '记录 101' not in read(205)
        search('',231)
        wait('5 个对话')
        click(229)
        wait('1 个对话')
        assert '工作室' in read(220)
        click(229)
        wait('5 个对话')
        click(216)
        wait('5 个对话')
        assert '读书会' in read(220)
        click(215)
        wait('5 个对话')
        click(223)
        wait('第 1 页')
        assert '记录 102' in read(205)
        write('保留未发送的草稿')
        click(232)
        wait('第 2 页')
        assert read(206)=='保留未发送的草稿'
        assert '记录 2' in read(205) and '记录 3' not in read(205)
        if len(sys.argv)>2:
            capture(h,sys.argv[2]+'.earlier.png')
        click(233)
        wait('第 1 页')
        assert '记录 102' in read(205)
        write('')
        click(217)
        assert not read(205) and not read(219) and not read(220)
        write('12 + 7 × 6 - 5')
        click(213)
        for _ in range(300):
            dlg=find(None,None,'#32770','伍陆 · 本机核算')
            pid=w.DWORD()
            if dlg and owner(dlg,c.byref(pid)) and pid.value==p.pid:
                break
            time.sleep(.01)
        else:
            raise AssertionError('missing local report')
        out=c.create_unicode_buffer(256)
        # The dialog can be discoverable before its label has been created.
        for _ in range(200):
            item=None
            while True:
                item=find(dlg,item,'Static',None)
                if not item: break
                message(item,13,len(out),c.addressof(out))
                if '49' in out.value: break
            if '49' in out.value: break
            time.sleep(.01)
        assert '49' in out.value
        assert post(dlg,16,0,0)
        for _ in range(200):
            if not find(None,None,'#32770','伍陆 · 本机核算'):break
            time.sleep(.01)
        assert not read(205) and not read(206)
        click(202)
        wait('在线授权')
        write('计算 6 × 7，核对结果。')
        click(207)
        click(208)
        wait('已暂停')
        time.sleep(.35)
        assert not read(205)
        click(208)
        wait('已完成')
        assert '42' in read(205) and '核对结果' in read(205)
        write('再算一次')
        click(207)
        wait('已完成')
        assert read(205).count('42')==2
        if len(sys.argv)>2:
            capture(h,sys.argv[2])
        write('不要写回')
        click(207)
        assert post(child(h,209),256,27,0)
        wait('你已接管')
        click(210)
        time.sleep(.65)
        assert not read(205) and not read(206)
        peak=memory(p).peak
        message(h,16)
        assert p.wait(timeout=3)==0
        return elapsed,idle/1048576,peak/1048576
    finally:
        if p.poll() is None:
            p.kill()
            p.wait()

samples=[run() for _ in range(1 if len(sys.argv)>2 else 5)]
print('chat n, medians (ready ms, idle MiB, process peak MiB)',len(samples),[round(statistics.median(a),2) for a in zip(*samples)])
