#!/usr/bin/env python3
"""Corre un comando y muestrea /proc cada 50 ms: pico de RSS de los procesos 'rattle' cuyo cmdline
contiene MATCH, separado por paso (contracts/theorem/typing/...), y su tiempo visto.
Uso: peak.py MATCH -- comando..."""
import os, sys, time, subprocess, json
match = sys.argv[1]
cmd = sys.argv[sys.argv.index('--') + 1:]
steps = {}
peak_total = 0
t0 = time.time()
p = subprocess.Popen(cmd)
def scan():
    global peak_total
    total = 0
    for pid in os.listdir('/proc'):
        if not pid.isdigit():
            continue
        try:
            with open(f'/proc/{pid}/cmdline', 'rb') as f:
                args = f.read().split(b'\0')
            if not args or not args[0].endswith(b'rattle'):
                continue
            if match.encode() not in b' '.join(args):
                continue
            step = args[1].decode() if len(args) > 1 else '?'
            with open(f'/proc/{pid}/status') as f:
                rss = next(int(l.split()[1]) for l in f if l.startswith('VmRSS:'))
            now = time.time() - t0
            s = steps.setdefault(step, {'peak_kib': 0, 'first_s': now, 'last_s': now})
            s['peak_kib'] = max(s['peak_kib'], rss)
            s['last_s'] = now
            total += rss
        except (FileNotFoundError, ProcessLookupError, StopIteration, PermissionError):
            pass
    peak_total = max(peak_total, total)
while p.poll() is None:
    scan()
    time.sleep(0.05)
out = {'exit': p.returncode, 'wall_s': round(time.time() - t0, 2), 'peak_total_mib': round(peak_total / 1024, 1),
       'steps': {k: {'peak_mib': round(v['peak_kib'] / 1024, 1), 'seen_s': round(v['last_s'] - v['first_s'], 2)} for k, v in steps.items()}}
print(json.dumps(out, indent=1), file=sys.stderr)
sys.exit(p.returncode)
