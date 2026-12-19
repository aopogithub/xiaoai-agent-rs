#!/usr/bin/env python3
"""ddns-go 源码补丁：控制台 CSS + 日志按钮移到保存旁 + 默认中文。
用法：在 ddns-go 源码目录执行 python3 patch.py <console.css路径>"""
import pathlib, sys
css = pathlib.Path(sys.argv[1]).read_text()
p = pathlib.Path("static/common.css")
if "xiaoai-agent" not in p.read_text():
    p.write_text(p.read_text() + css)
p = pathlib.Path("web/writing.html"); s = p.read_text()
btn = '''<button data-i18n="Logs" class="btn btn-info btn-sm" id="logsBtn" data-toggle="tooltip" data-placement="bottom">
            Logs
          </button>'''
if btn in s:
    s = s.replace(btn, "", 1)
    s = s.replace('<button data-i18n="Save" class="btn btn-primary submit_btn">Save</button>',
        '<button data-i18n="Save" class="btn btn-primary submit_btn">Save</button>\n'
        '            <button data-i18n="Logs" class="btn btn-primary" id="logsBtn" '
        'style="margin-left:8px">Logs</button>', 1)
    p.write_text(s)
p = pathlib.Path("static/i18n.js"); s = p.read_text()
s = s.replace("return localStorage.getItem('lang') || (navigator.language",
              "return localStorage.getItem('lang') || 'zh' || (navigator.language", 1)
p.write_text(s)
print("patched")
