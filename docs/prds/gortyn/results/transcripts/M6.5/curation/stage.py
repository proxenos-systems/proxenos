# gortyn/6.5 close — stage the committed evidence from ~/grant-evidence/6-ops (S0, 2026-10-06).
#
# Usage: /usr/bin/python3 -I stage.py <src 6-ops dir> <out dir, must not exist> <crops scratch dir, must not exist>
#
# Selects what the close commits, proves every dropped audit page is a slice of the ONE contiguous span,
# crops the screenshots to the sheet (full frames never leave ~/grant-evidence; their sha256 go in the
# report) and writes <out>/M6.5/curation/report.json. Packing into one text file per attempt (option C)
# is tools/gortyn-m65's job (S1), so its self-test covers the round trip; this stages the loose tree.
# Never deletes; refuses an existing out dir (re-run into a fresh one). Needs `stack` beside it (swiftc -O
# stack.swift -o stack), and `sips` + `oxipng` on PATH.
import hashlib, json, os, re, shutil, stat, subprocess, sys

SRC, OUT, CROPS = (os.path.abspath(os.path.expanduser(a)) for a in sys.argv[1:4])
SPAN_SOURCE = 'flagship/pf-flagship-1/host/fenced-F/rows.json'  # the widest F-fenced read
SPAN_LO, SPAN_HI = 1262592, 1297021  # rows with since 1262591 < seq <= fence 1297021

problems = []
report = {'source': SRC, 'span': {}, 'subsumed': [], 'outside_span_rows': 0, 'dropped_bytes': {},
          'screens': [], 'phone': [], 'kept': {}, 'problems': problems}

def sha(p):
    h = hashlib.sha256()
    with open(p, 'rb') as f:
        for b in iter(lambda: f.read(1 << 20), b''):
            h.update(b)
    return h.hexdigest()

def row_line(r):
    return json.dumps(r, separators=(',', ':'), ensure_ascii=False)

os.makedirs(OUT)
os.makedirs(CROPS)
M65 = os.path.join(OUT, 'M6.5')
OPS = os.path.join(OUT, 'M6-ops')

# --- 1. the span ------------------------------------------------------------------------------
span_rows = json.load(open(os.path.join(SRC, SPAN_SOURCE)))
seqs = [r['sequence'] for r in span_rows]
if seqs != list(range(SPAN_LO, SPAN_HI + 1)):
    problems.append('span is not exactly %d..%d contiguous' % (SPAN_LO, SPAN_HI))
by_seq = {r['sequence']: row_line(r) for r in span_rows}
os.makedirs(M65)
span_path = os.path.join(M65, 'audit-span-mac-dev.jsonl')
with open(span_path, 'w') as f:
    for r in span_rows:
        f.write(row_line(r) + '\n')
report['span'] = {'source': SPAN_SOURCE, 'first': SPAN_LO, 'last': SPAN_HI, 'rows': len(span_rows),
                  'sha256': sha(span_path)}

# --- 2. selection rules -----------------------------------------------------------------------
HS_KEEP = re.compile(r'^hs/(ssh/config|sign(-\d+)?\.txt|pf-sign\.txt)$')
ROW_PAGES = re.compile(r'(^flagship/[^/]+/host/(fenced-[^/]+|provisional)/(page-\d+|rows)\.json$)'
                       r'|(^inference/[^/]+/rows\.json$)|(^checkpoints/[^/]+/fence/tail-\d+\.json$)')

def classify(rel):
    """-> ('keep', dest) | ('rows', None) | ('screen', None) | ('phone', None) | ('drop', bucket)"""
    p = rel.split('/')
    if p[-1] == '.DS_Store':
        return 'drop', 'ds_store'
    if ROW_PAGES.match(rel):
        return 'rows', None
    top = p[0]
    if top == 'demo':
        return 'drop', 'demo'
    if top == 'rig':
        return ('drop', 'rig_state') if p[1] == 'state' else ('keep', os.path.join(M65, rel))
    if top == 'ceremony':
        if p[1] == 'phone' and rel.endswith('.png'):
            return 'phone', None
        return 'keep', os.path.join(OPS, rel)
    if top == 'flagship':
        a = '/'.join(p[2:])
        if a.startswith('hs/'):
            return ('keep', os.path.join(M65, rel)) if HS_KEEP.match(a) else ('drop', 'guest_home')
        if a.startswith('host/screens/'):
            return 'screen', None
        if a.startswith('ws/keys/'):
            return 'drop', 'ws_keys_copies'
        return 'keep', os.path.join(M65, rel)
    return 'keep', os.path.join(M65, rel)

keys_sha = {f: sha(os.path.join(SRC, 'keys', f)) for f in os.listdir(os.path.join(SRC, 'keys'))}
outside = {}
for dp, dn, fn in os.walk(SRC):
    dn.sort()
    for f in sorted(fn):
        full = os.path.join(dp, f)
        rel = os.path.relpath(full, SRC)
        kind, dest = classify(rel)
        st = os.lstat(full)
        if not stat.S_ISREG(st.st_mode):  # links and sockets are never followed or copied
            if kind != 'drop':
                problems.append('non-regular file in the selected set: %s' % rel)
            report['dropped_bytes']['non_regular'] = report['dropped_bytes'].get('non_regular', 0) + 1
            continue
        if kind == 'keep':
            os.makedirs(os.path.dirname(dest), exist_ok=True)
            shutil.copy2(full, dest)
        elif kind == 'rows':
            rows = json.load(open(full))
            inside = mismatched = 0
            for r in rows:
                s, line = r['sequence'], row_line(r)
                if SPAN_LO <= s <= SPAN_HI:
                    inside += 1
                    if by_seq[s] != line:
                        mismatched += 1
                elif s in outside and outside[s] != line:
                    problems.append('outside-span row %d differs between sources (%s)' % (s, rel))
                else:
                    outside[s] = line
            if mismatched:
                problems.append('%s: %d rows differ from the span' % (rel, mismatched))
            report['subsumed'].append({'file': rel, 'sha256': sha(full), 'rows': len(rows),
                                       'in_span': inside, 'outside': len(rows) - inside,
                                       'mismatched': mismatched})
        elif kind == 'drop':
            report['dropped_bytes'][dest] = report['dropped_bytes'].get(dest, 0) + st.st_size
            if dest == 'ws_keys_copies' and keys_sha.get(f) != sha(full):
                problems.append('%s differs from keys/%s' % (rel, f))
if outside:
    with open(os.path.join(M65, 'audit-outside-span.jsonl'), 'w') as fo:
        for s in sorted(outside):
            fo.write(outside[s] + '\n')
report['outside_span_rows'] = len(outside)

# --- 3. screenshots: crops only (sips: -c H W --cropOffset Y X) ---------------------------------
# One committed image per frame: its parts, cropped from that ONE frame, stacked top to bottom with a
# visible 4 px grey divider (stack.swift, beside this script) so the join never reads as adjacency.
# The operator (S0): keep the timestamp WITH the sheet — the menu-bar clock goes on top. Stacked, not
# one contiguous crop: the wallpaper between them costs ~1 MB a frame (measured), for no evidence.
SHEET = (420, 360, 280, 1740)          # the sheet, centred on the 3840x1600 main display
MENUBAR_CLOCK = (34, 300, 1, 3539)     # y=1, not 0: sips treats a zero offset as unset
ARM6_CLOCK = (207, 768, 128, 1280)     # the demo's clock pane in the 2560x1440 video stills
DIVIDER_PX = 4
STACK = os.path.join(os.path.dirname(os.path.abspath(__file__)), 'stack')
CROP_SPECS = [  # (attempt dir, timestamp or still name, [boxes, top to bottom], output name)
    ('arm2-1', '11.23.11', [MENUBAR_CLOCK, SHEET], 'arm2-1-11.23.11-sheet'),
    ('arm4-1', '11.25.41', [MENUBAR_CLOCK, SHEET], 'arm4-1-11.25.41-sheet'),
    ('arm7-1', '11.26.57', [MENUBAR_CLOCK, SHEET], 'arm7-1-11.26.57-sheet'),
    ('arm2b-1', '11.27.48', [MENUBAR_CLOCK, SHEET], 'arm2b-1-11.27.48-sheet'),
    ('arm9-setup-1', '11.31.19', [MENUBAR_CLOCK, SHEET], 'arm9-setup-1-11.31.19-sheet'),
    ('arm9-nosetup-1', '11.34.33', [MENUBAR_CLOCK, SHEET], 'arm9-nosetup-1-11.34.33-sheet'),
    ('arm9-shared-1', '11.35.47', [MENUBAR_CLOCK, SHEET], 'arm9-shared-1-11.35.47-sheet'),
    ('arm9-claude-1', '11.40.28', [MENUBAR_CLOCK, SHEET], 'arm9-claude-1-11.40.28-sheet'),
    ('rehearse-confirm-1', '11.43.15', [MENUBAR_CLOCK, SHEET], 'rehearse-confirm-1-11.43.15-sheet'),
    ('rehearse-confirm-1', '11.43.21', [MENUBAR_CLOCK, SHEET], 'rehearse-confirm-1-11.43.21-sheet'),
    ('drain1-A-1', '11.48.47', [MENUBAR_CLOCK, SHEET], 'drain1-11.48.47-sheet'),  # drain1-B-1 holds the same frames
    ('drain1-A-1', '11.48.52', [MENUBAR_CLOCK, (240, 540, 1090, 2915)], 'drain1-11.48.52-bitwarden'),
    ('arm6-1', 'video-15-59-56-sheet-up-T-4s', [ARM6_CLOCK, (470, 364, 288, 926)], 'arm6-1-T-4s-sheet'),
    ('arm6-1', 'video-16-00-05-after-touch-T+5s', [ARM6_CLOCK], 'arm6-1-T+5s-clock'),
]

def find_frame(attempt, key):
    d = os.path.join(SRC, 'flagship', attempt, 'host/screens')
    hits = [f for f in sorted(os.listdir(d)) if key in f and '(2)' not in f and f.endswith('.png')]
    if len(hits) != 1:
        problems.append('frame %s/%s: %d matches' % (attempt, key, len(hits)))
        return None
    return os.path.join(d, hits[0])

screens_out = os.path.join(M65, 'screens')
os.makedirs(screens_out)
for attempt, key, boxes, name in CROP_SPECS:
    src = find_frame(attempt, key)
    if not src:
        continue
    pieces = []
    for i, (h, w, y, x) in enumerate(boxes):
        piece = os.path.join(CROPS, '%s.part%d.png' % (name, i))
        subprocess.run(['sips', '-c', str(h), str(w), '--cropOffset', str(y), str(x), src, '--out', piece],
                       check=True, capture_output=True)
        pieces.append(piece)
    out = os.path.join(screens_out, name + '.png')
    if len(pieces) == 1:
        shutil.copy2(pieces[0], out)
    else:
        subprocess.run([STACK, out, str(DIVIDER_PX)] + pieces, check=True)
    subprocess.run(['oxipng', '-q', '-o', '4', '--strip', 'safe', out], check=True)
    shutil.copy2(out, os.path.join(CROPS, name + '.png'))
    report['screens'].append({'crop': 'M6.5/screens/' + name + '.png', 'from': os.path.relpath(src, SRC),
                              'from_sha256': sha(src), 'boxes_hwyx_top_to_bottom': [list(b) for b in boxes],
                              'divider_px': DIVIDER_PX if len(boxes) > 1 else 0, 'sha256': sha(out)})
# every full frame, cropped or not, is listed by hash; none is committed
cropped_from = {s['from'] for s in report['screens']}
for dp, dn, fn in os.walk(os.path.join(SRC, 'flagship')):
    for f in sorted(fn):
        if '/host/screens' in dp and f.endswith('.png'):
            rel = os.path.relpath(os.path.join(dp, f), SRC)
            if rel not in cropped_from:
                report['screens'].append({'frame_not_committed': rel, 'sha256': sha(os.path.join(dp, f))})
for t in ('11.48.47', '11.48.52'):
    a, b = find_frame('drain1-A-1', t), find_frame('drain1-B-1', t)
    if a and b and sha(a) != sha(b):
        problems.append('drain1 A/B frames at %s differ' % t)

# --- 4. phone screens: half scale, status bar kept, lossless -----------------------------------
phone_out = os.path.join(OPS, 'ceremony/phone')
os.makedirs(phone_out, exist_ok=True)
for i in (1, 2, 3, 4):
    src = os.path.join(SRC, 'ceremony/phone/request-29-%d.png' % i)
    out = os.path.join(phone_out, 'request-29-%d.png' % i)
    # The status bar stays (operator, S0): its 11:12 corroborates the import time; it shows only
    # time, silent mode, Wi-Fi and battery.
    subprocess.run(['sips', '-Z', '1311', src, '--out', out], check=True, capture_output=True)
    subprocess.run(['oxipng', '-q', '-o', '4', '--strip', 'safe', out], check=True)
    shutil.copy2(out, os.path.join(CROPS, 'phone-request-29-%d.png' % i))
    report['phone'].append({'file': 'M6-ops/ceremony/phone/request-29-%d.png' % i, 'from_sha256': sha(src),
                            'transform': 'scale 50% (status bar kept), oxipng -o 4 --strip safe',
                            'sha256': sha(out)})

# --- 5. the script itself + the kept manifest ---------------------------------------------------
cur = os.path.join(M65, 'curation')
os.makedirs(cur)
shutil.copy2(os.path.abspath(__file__), os.path.join(cur, 'stage.py'))
shutil.copy2(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'stack.swift'), os.path.join(cur, 'stack.swift'))
for dp, dn, fn in os.walk(OUT):
    for f in sorted(fn):
        p = os.path.join(dp, f)
        report['kept'][os.path.relpath(p, OUT)] = {'bytes': os.path.getsize(p), 'sha256': sha(p)}
with open(os.path.join(cur, 'report.json'), 'w') as f:
    json.dump(report, f, indent=1, sort_keys=True)
    f.write('\n')

n = len(report['kept'])
b = sum(v['bytes'] for v in report['kept'].values())
print('kept %d files, %.2f MB; subsumed %d row files; outside-span rows %d; problems %d'
      % (n, b / 1e6, len(report['subsumed']), len(outside), len(problems)))
for p in problems:
    print('PROBLEM:', p)
sys.exit(1 if problems else 0)
