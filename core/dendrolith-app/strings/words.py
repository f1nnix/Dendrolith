#!/usr/bin/env python3
"""Words of the interface that have no translation, and translations nobody asks for.

    python3 core/dendrolith-app/strings/words.py
"""
import json, re, pathlib
here = pathlib.Path(__file__).parent
root = here.parent.parent.parent
used = {}
text = r'"((?:[^"\\]|\\.)*)"'
def add(s, where):
    s = json.loads('"' + s.replace('\\u{', '\\u{') + '"') if '\\u{' not in s else s
    if re.search('[A-Za-z]', s) and not re.fullmatch(r'[a-z]+\.[a-z-]+', s): used.setdefault(s, where)
for f in (root / 'core').glob('dendrolith-*/src/*.rs'):
    src = f.read_text().split('#[cfg(test)]')[0]
    for m in re.finditer(r'\b(?:t|tf|tn|button|text|check|choice|folder|long)\(\s*' + text, src): add(m[1], f.name)
    for m in re.finditer(r'\b(?:add|section)\((?:&mut out, )?' + text, src): add(m[1], f.name)
    for m in re.finditer(r'\badd\(if [^{]*\{ ' + text + r' \} else \{ ' + text, src): add(m[1], f.name); add(m[2], f.name)
for f in (root / 'macos/Sources/Dendrolith').glob('*.swift'):
    if f.name in ('Scenario.swift', 'SelfTest.swift'): continue
    src = f.read_text()
    for m in re.finditer(r'\bL\(\s*' + text, src): add(m[1], f.name)
    # One of two words, and the words the little program for passwords gets.
    for m in re.finditer(r'\bL\([^"\n]*\?[^\n]*', src):
        for w in re.finditer(text, m[0]): add(w[1], f.name)
    for m in re.finditer(r'static let words = \[(.*?)\]', src):
        for w in re.finditer(text, m[1]): add(w[1], f.name)
for l in (here.parent / 'src/menu.txt').read_text().splitlines():
    s = l.strip().split(' | ')[0].split(' @')[0].strip()
    if s and s != '-': used.setdefault(s, 'menu.txt')
ru = json.loads((here / 'ru.json').read_text())
for s, w in sorted(used.items(), key=lambda x: (x[1], x[0])):
    if s not in ru: print(f'{w}\t{s}')
for s in ru:
    if s not in used: print(f'nobody asks for\t{s}')
