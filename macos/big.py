#!/usr/bin/env python3
"""Makes the folder speed is measured with. Everything in it is invented.

    python3 macos/big.py <folder>

tall: 60,000 commits, 5,000 files, 3,000 of them changed and 7,000 new, one of
      100,000 lines with 20,000 changed, 80 branches, 400 tags
wide: a repository with 120 others in it, each with a change
"""
import os, random, shutil, subprocess, sys, time
root = os.path.realpath(sys.argv[1])
shutil.rmtree(root, ignore_errors=True)
os.makedirs(root)
conf = root + '/gitconfig'
open(conf, 'w').write('[user]\n\tname = Ada Finch\n\temail = ada@example.com\n[init]\n\tdefaultBranch = main\n[protocol "file"]\n\tallow = always\n')
env = dict(os.environ, GIT_CONFIG_NOSYSTEM='1', GIT_CONFIG_GLOBAL=conf)
def git(d, *a, **k): return subprocess.run(['git', '-C', d, *a], env=env, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, **k)
rnd, now = random.Random(7), int(time.time())
who = ['Ada Finch <ada@example.com>', 'Bruno Hale <bruno@example.com>', 'Cleo Marsh <cleo@example.com>', 'Dov Lind <dov@example.com>']
verb = 'Water Prune Count Move Graft Cover Pick Weigh Plant Sort'.split()
noun = 'apples pears plums ladders baskets rows roots crates paths gates'.split()
line = lambda i: f'    let tree{i} = row.plant("{noun[i % 10]}", {i * 7 % 1000}); // {verb[i % 10].lower()} it later\n'

def stream(d, commits, files, long=0):
    p = subprocess.Popen(['git', '-C', d, 'fast-import', '--quiet', '--done'], env=env, stdin=subprocess.PIPE)
    w = p.stdin.write
    names = [f'src/{noun[i % 10]}/{verb[i // 10 % 10].lower()}/part{i}.rs' for i in range(files)]
    def data(s): b = s.encode(); w(b'data %d\n' % len(b)); w(b); w(b'\n')
    body = lambda i, n: ''.join(line(i + k) for k in range(20)) + f'// {n}\n'
    side = last = tip = None
    for n in range(1, commits + 1):
        t = now - (commits - n) * 900
        fork = n > 10 and side is None and n % 23 == 0
        ref = 'side' if fork or side and n - side < 6 else 'main'
        w(f'commit refs/heads/{ref}\nmark :{n}\ncommitter {who[n % 4]} {t} +0000\n'.encode())
        join = side and ref == 'main' and n - side == 6
        data(f"Merge branch 'side'" if join else f'{verb[rnd.randrange(10)]} the {noun[rnd.randrange(10)]} in row {n}\n\nThey were in the way.')
        if fork: w(b'from :%d\n' % last)
        if join: w(b'merge :%d\n' % tip)
        if n == 1:
            for i, f in enumerate(names): w(f'M 644 inline {f}\n'.encode()); data(body(i, 0))
            if long: w(b'M 644 inline src/long.rs\n'); data(''.join(line(i) for i in range(long)))
        elif n == commits - 1:
            for i in range(0, min(1500, files)): w(f'M 644 inline {names[i]}\n'.encode()); data(body(i, n))
        elif not join:
            i = rnd.randrange(files); w(f'M 644 inline {names[i]}\n'.encode()); data(body(i, n))
        side = n if fork else None if join else side
        if ref == 'main': last = n
        else: tip = n
    w(b'done\n'); p.stdin.close(); p.wait()
    git(d, 'reset', '-q', '--hard', 'main')
    return names

tall = root + '/tall'
git(root, 'init', '-q', tall)
names = stream(tall, 60000, 5000, 100000)
refs = ''.join(f'create refs/heads/work/{noun[i % 10]}-{i} main~{i * 31}\n' for i in range(80)) + ''.join(f'create refs/tags/v{i // 20}.{i % 20} main~{i * 97}\n' for i in range(400))
git(tall, 'update-ref', '--stdin', input=refs.encode())
for f in names[1500:4500]:
    s = open(f'{tall}/{f}').read()
    open(f'{tall}/{f}', 'w').write(s.replace('later', 'today', 3))
for i in range(7000):
    d = f'{tall}/new/{noun[i % 10]}/{i % 70}'
    os.makedirs(d, exist_ok=True)
    open(f'{d}/seed{i}.rs', 'w').write(line(i))
s = open(tall + '/src/long.rs').readlines()
open(tall + '/src/long.rs', 'w').writelines(l.replace('later', 'today') if i % 5 == 0 else l for i, l in enumerate(s))

wide = root + '/wide'
git(root, 'init', '-q', wide)
stream(wide, 300, 50)
one = root + '/one'
git(root, 'init', '-q', one)
n = stream(one, 200, 30)
open(f'{one}/{n[0]}', 'a').write('// tomorrow\n')
for i in range(120):
    d = f'{wide}/{noun[i % 10]}/{noun[i // 10 % 10]}{i}'
    os.makedirs(os.path.dirname(d), exist_ok=True)
    subprocess.run(['cp', '-Rc', one, d], check=True)
shutil.rmtree(one)
