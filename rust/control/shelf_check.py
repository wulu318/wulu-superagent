"""Windows UI persistence test. Use a fresh temporary fixture directory only."""
import ctypes as c
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile
import time
from window_check import capture, child, message, post, window, find, owner, w


def run(root, restart):
    p = subprocess.Popen([sys.argv[1], '--test-chat'],
                         env=dict(os.environ, TMP=root, TEMP=root))
    try:
        h = window(p, True)

        def read(i):
            buf = c.create_unicode_buffer(4096)
            message(child(h, i), 13, len(buf), c.addressof(buf))
            return buf.value

        def wait(note):
            for _ in range(500):
                if note in read(212):
                    return
                time.sleep(.01)
            raise AssertionError(read(212))

        def click(i):
            message(child(h, i), 245)

        def approve(i, yes):
            assert post(child(h, i), 245, 0, 0)
            for _ in range(500):
                dlg = find(None, None, '#32770', '伍陆 · 本次授权')
                pid = w.DWORD()
                if dlg and owner(dlg, c.byref(pid)) and pid.value == p.pid:
                    button = child(dlg, 6 if yes else 7)
                    if button:
                        message(button, 245)
                        for _ in range(300):
                            if find(None, None, '#32770', '伍陆 · 本次授权') != dlg:
                                return
                            time.sleep(.01)
                        raise AssertionError('dialog still open')
                time.sleep(.01)
            raise AssertionError('missing confirmation')

        wait('离线测试')
        click(226)
        wait('请先刷新')
        click(202)
        wait('在线授权')
        key = 'FIXTURE_SAMPLE_中文'
        if not restart:
            for value in [key, '草稿保密']:
                buf = c.create_unicode_buffer(value)
                message(child(h, 206), 12, 0, c.addressof(buf))
                if value == key:
                    click(207)
                    wait('已完成')
            approve(225, False)
            assert not list(Path(root).rglob('chat-*.db'))
            approve(225, True)
            wait('已加密保存')
            assert read(206) == '草稿保密'
        else:
            assert not read(205)
            click(226)
            wait('已恢复')
            assert key in read(205) and '42' in read(205) and not read(206)
            if len(sys.argv) > 2:
                capture(h, sys.argv[2])
            approve(227, False)
            approve(227, True)
            wait('已删除')
            assert key in read(205)
            click(210)
            click(226)
            wait('还没有保存')
            assert not read(205)
        message(h, 16)
        assert p.wait(timeout=5) == 0
    finally:
        if p.poll() is None:
            p.kill()
            p.wait()


with tempfile.TemporaryDirectory() as root:
    run(root, False)
    db, = Path(root).rglob('chat-*.db')
    assert b'FIXTURE_SAMPLE' not in db.read_bytes()
    run(root, True)
    con = sqlite3.connect(db)
    assert con.execute('SELECT count(*) FROM chats').fetchone() == (0,)
    con.close()
    print('PASS: declined save, encrypted snapshot, process restart, draft exclusion, cancel and delete')
