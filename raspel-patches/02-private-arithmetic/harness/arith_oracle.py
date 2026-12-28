"""Brute-force oracle for Raspel's symbolic disclosure contract with private arithmetic.
Generates random policies and programs whose Int expressions use + - * / min max,
runs `raspelc prove`, and compares the verdict with exhaustive enumeration of the
same finite domain. Based on the research disclosure oracle (no arithmetic)."""
import random, subprocess, sys, os, tempfile, itertools, collections, json
RC = os.environ.get('RC', "compiler/target/release/raspelc")
ENV = dict(os.environ)
TEXTS = ['"a"', '"b"', '"c"']

class Gen:
    def __init__(s, r, cfg):
        s.r = r; s.bools = cfg['bools']; s.ints = cfg['ints']; s.texts = cfg['texts']
    def lit_int(s): return ('lit', s.r.randint(0, 4), 'Int')
    def int_e(s, d):
        x = s.r.random()
        if d <= 0 or x < 0.45: return ('in', s.r.choice(s.ints)) if s.ints and s.r.random() < .8 else s.lit_int()
        if x < 0.6: return ('sel', s.bool_e(d - 1), s.int_e(d - 1), s.int_e(d - 1))
        if x < 0.75: return ('ar', s.r.choice(['+', '-']), s.int_e(d - 1), s.int_e(d - 1))
        if x < 0.83: return ('mulk', s.int_e(d - 1), s.r.choice([-3, -2, -1, 0, 2, 3]))
        if x < 0.9: return ('divk', s.int_e(d - 1), s.r.choice([1, 2, 3]))
        return ('mm', s.r.choice(['min', 'max']), s.int_e(d - 1), s.int_e(d - 1))
    def text_e(s, d):
        x = s.r.random()
        if d <= 0 or x < 0.6:
            return ('in', s.r.choice(s.texts)) if s.texts and s.r.random() < .6 else ('lit', s.r.choice(TEXTS), 'Text')
        return ('sel', s.bool_e(d - 1), s.text_e(d - 1), s.text_e(d - 1))
    def bool_e(s, d):
        x = s.r.random()
        if d <= 0 or x < 0.2:
            if s.bools and s.r.random() < .5: return ('in', s.r.choice(s.bools))
            if s.ints: return ('cmp', s.r.choice(['>', '<', '>=', '<=']), ('in', s.r.choice(s.ints)), s.lit_int())
            return ('lit', s.r.random() < .5, 'Bool')
        if x < 0.4 and s.ints: return ('cmp', s.r.choice(['>', '<', '>=', '<=']), s.int_e(d - 1), s.int_e(d - 1))
        if x < 0.5 and s.texts: return ('eq', s.r.choice(['==', '!=']), s.text_e(d - 1), s.text_e(d - 1))
        if x < 0.58 and s.ints: return ('eq', s.r.choice(['==', '!=']), s.int_e(d - 1), s.int_e(d - 1))
        if x < 0.68: return ('not', s.bool_e(d - 1))
        if x < 0.85: return (s.r.choice(['and', 'or']), s.bool_e(d - 1), s.bool_e(d - 1))
        return ('sel', s.bool_e(d - 1), s.bool_e(d - 1), s.bool_e(d - 1))
    def any_e(s, d):
        x = s.r.random()
        if x < 0.6: return s.bool_e(d)
        if x < 0.85 or not s.texts: return s.int_e(d) if s.ints else s.bool_e(d)
        return s.text_e(d)

def src(e):
    t = e[0]
    if t == 'in': return e[1]
    if t == 'lit':
        if e[2] == 'Bool': return 'true' if e[1] else 'false'
        return str(e[1])
    if t in ('cmp', 'eq'): return f"({src(e[2])} {e[1]} {src(e[3])})"
    if t == 'not': return f"!({src(e[1])})"
    if t == 'and': return f"({src(e[1])} && {src(e[2])})"
    if t == 'or': return f"({src(e[1])} || {src(e[2])})"
    if t == 'sel': return f"(if {src(e[1])} {{ {src(e[2])} }} else {{ {src(e[3])} }})"
    if t == 'ref': return e[1]
    if t == 'ar': return f"({src(e[2])} {e[1]} {src(e[3])})"
    if t == 'mulk': return f"({src(e[1])} * {e[2]})"
    if t == 'divk': return f"({src(e[1])} / {e[2]})"
    if t == 'mm': return f"{e[1]}({src(e[2])}, {src(e[3])})"
    raise ValueError(e)

def ev(e, w):
    t = e[0]
    if t == 'in': return w[e[1]]
    if t == 'lit': return e[1]
    if t == 'cmp':
        a, b = ev(e[2], w), ev(e[3], w)
        return {'>': a > b, '<': a < b, '>=': a >= b, '<=': a <= b}[e[1]]
    if t == 'eq':
        a, b = ev(e[2], w), ev(e[3], w); return (a == b) if e[1] == '==' else (a != b)
    if t == 'not': return not ev(e[1], w)
    if t == 'and': return ev(e[1], w) and ev(e[2], w)
    if t == 'or': return ev(e[1], w) or ev(e[2], w)
    if t == 'sel': return ev(e[2], w) if ev(e[1], w) else ev(e[3], w)
    if t == 'ref': return ev(e[2], w)
    if t == 'ar': a, b = ev(e[2], w), ev(e[3], w); return a + b if e[1] == '+' else a - b
    if t == 'mulk': return ev(e[1], w) * e[2]
    if t == 'divk': return ev(e[1], w) // e[2]
    if t == 'mm': a, b = ev(e[2], w), ev(e[3], w); return min(a, b) if e[1] == 'min' else max(a, b)

def gen_case(seed):
    r = random.Random(seed)
    cfg = {'bools': [f"b{i}" for i in range(r.randint(0, 2))],
           'ints': [f"x{i}" for i in range(r.randint(1, 2))],
           'texts': [f"t{i}" for i in range(r.choice([0, 0, 1]))]}
    g = Gen(r, cfg)
    hi = r.choice([2, 3, 4])
    assumes = [('and', ('cmp', '>=', ('in', x), ('lit', 0, 'Int')), ('cmp', '>=', ('lit', hi, 'Int'), ('in', x))) for x in cfg['ints']]
    for t in cfg['texts']:
        assumes.append(('or', ('eq', '==', ('in', t), ('lit', '"a"', 'Text')), ('or', ('eq', '==', ('in', t), ('lit', '"b"', 'Text')), ('eq', '==', ('in', t), ('lit', '"c"', 'Text')))))
    if r.random() < .3: assumes.append(g.bool_e(2))
    obs = ['o', 'p'] if r.random() < .6 else ['o']
    scopes = {}
    for o in obs:
        scopes[o] = {'kind': 'obs', 'budget': r.choice([0, 1, 1, 2, 2, 3]), 'knows': [], 'allow': [], 'preserve': [], 'retain': []}
        for _ in range(r.choice([0, 0, 1])): scopes[o]['knows'].append(g.bool_e(1) if r.random() < .5 else ('in', r.choice(cfg['bools'] + cfg['ints'] + cfg['texts'])))
        for _ in range(r.randint(0, 3)): scopes[o]['allow'].append(g.any_e(2))
        if r.random() < .25: scopes[o]['preserve'].append(g.any_e(1))
        if r.random() < .25: scopes[o]['retain'].append((r.randint(1, 4), g.any_e(1)))
    if len(obs) == 2 and r.random() < .5:
        c = {'kind': 'coal', 'members': obs[:], 'budget': r.choice([0, 1, 2, 3]), 'knows': [], 'allow': [g.any_e(2) for _ in range(r.randint(0, 3))], 'preserve': [], 'retain': []}
        if r.random() < .3: c['preserve'].append(g.any_e(1))
        if r.random() < .3: c['retain'].append((r.randint(1, 4), g.any_e(1)))
        scopes['c'] = c
    # program: mostly functions of allowed/known facts
    rel = []
    for _ in range(r.randint(1, 5)):
        x = r.random()
        if x < .12:
            rel.append(('stop', g.bool_e(1)))
            continue
        o = r.choice(obs); facts = scopes[o]['allow'] + scopes[o]['knows']
        if facts and r.random() < .7:
            f = r.choice(facts)
            y = r.random()
            if y < .3: e = f
            elif y < .5 and isinstance(ev(f, defaultw(cfg)), bool): e = ('not', f)
            elif y < .7: 
                f2 = r.choice(facts)
                e = ('sel', f, f2, r.choice(facts)) if isinstance(ev(f, defaultw(cfg)), bool) and typ(f2, cfg) == typ(r.choice(facts), cfg) else f
                if e[0] == 'sel' and typ(e[2], cfg) != typ(e[3], cfg): e = f
            else:
                e = ('sel', f, ('lit', '"A"', 'Text'), ('lit', '"B"', 'Text')) if typ(f, cfg) == 'Bool' else f
        else:
            e = g.any_e(2)
        guard = None
        kind = 'reveal'
        if r.random() < .3:
            facts_b = [f for f in facts if typ(f, cfg) == 'Bool']
            guard = r.choice(facts_b) if facts_b and r.random() < .6 else g.bool_e(1)
            if r.random() < .3: kind = 'request'
        rel.append((kind, e, o, guard))
    if not any(x[0] != 'stop' for x in rel):
        rel.append(('reveal', g.bool_e(1), obs[0], None))
    return cfg, assumes, scopes, rel

def defaultw(cfg):
    w = {b: False for b in cfg['bools']}; w.update({x: 0 for x in cfg['ints']}); w.update({t: 'a' for t in cfg['texts']}); return w

def typ(e, cfg):
    v = ev(e, defaultw(cfg))
    if isinstance(v, bool): return 'Bool'
    if isinstance(v, int): return 'Int'
    return 'Text'

def lit_value_fix(e):
    """convert text literal tokens to python strings for evaluation"""
    if e[0] == 'lit' and e[2] == 'Text': return ('lit', e[1].strip('"'), 'Text', e[1])
    if e[0] == 'lit': return e
    if e[0] == 'in': return e
    return (e[0],) + tuple(lit_value_fix(x) if isinstance(x, tuple) else x for x in e[1:])

def render(cfg, assumes, scopes, rel):
    decl = "".join(f"input {b}: Bool;\n" for b in cfg['bools']) + "".join(f"input {x}: Int;\n" for x in cfg['ints']) + "".join(f"input {t}: Text;\n" for t in cfg['texts'])
    pol = decl + "".join(f"assume {src(a)};\n" for a in assumes)
    for n, s in scopes.items():
        if s['kind'] == 'obs': pol += f"observer {n} budget {s['budget']};\n"
        else: pol += f"coalition {n} {' '.join(s['members'])} budget {s['budget']};\n"
    for n, s in scopes.items():
        pol += "".join(f"knows {n} {src(k)};\n" for k in s['knows'])
        pol += "".join(f"allow {n} {src(a)};\n" for a in s['allow'])
        pol += "".join(f"preserve {n} {src(a)};\n" for a in s['preserve'])
        pol += "".join(f"retain {n} {k} values of {src(a)};\n" for k, a in s['retain'])
    prog = decl
    for x in rel:
        if x[0] == 'stop': prog += f"stop when {src(x[1])};\n"
        else:
            kind, e, o, gd = x
            if kind == 'request': prog += f"request {src(e)} by {o} when {src(gd)};\n"
            else: prog += f"reveal {src(e)} to {o}" + (f" when {src(gd)}" if gd is not None else "") + ";\n"
    return pol, prog

def EV(e, w):
    # text literal strings in AST are quoted; strip quotes at eval
    t = e[0]
    if t == 'lit' and e[2] == 'Text': return e[1].strip('"')
    if t in ('in',): return w[e[1]]
    if t == 'lit': return e[1]
    if t == 'cmp':
        a, b = EV(e[2], w), EV(e[3], w)
        return {'>': a > b, '<': a < b, '>=': a >= b, '<=': a <= b}[e[1]]
    if t == 'eq':
        a, b = EV(e[2], w), EV(e[3], w); return (a == b) if e[1] == '==' else (a != b)
    if t == 'not': return not EV(e[1], w)
    if t == 'and': return EV(e[1], w) and EV(e[2], w)
    if t == 'or': return EV(e[1], w) or EV(e[2], w)
    if t == 'sel': return EV(e[2], w) if EV(e[1], w) else EV(e[3], w)
    if t == 'ar': a, b = EV(e[2], w), EV(e[3], w); return a + b if e[1] == '+' else a - b
    if t == 'mulk': return EV(e[1], w) * e[2]
    if t == 'divk': return EV(e[1], w) // e[2]
    if t == 'mm': a, b = EV(e[2], w), EV(e[3], w); return min(a, b) if e[1] == 'min' else max(a, b)

def worlds(cfg, assumes):
    hi = 6
    doms = [(b, [False, True]) for b in cfg['bools']] + [(x, list(range(-1, hi))) for x in cfg['ints']] + [(t, ['a', 'b', 'c', 'zz']) for t in cfg['texts']]
    out = []
    for vals in itertools.product(*[d for _, d in doms]):
        w = dict(zip([n for n, _ in doms], vals))
        if all(EV(a, w) for a in assumes): out.append(w)
    return out

def oracle(cfg, assumes, scopes, rel):
    W = worlds(cfg, assumes)
    if not W: return {'ok': False, 'why': 'empty domain'}
    def members(n): return scopes[n]['members'] if scopes[n]['kind'] == 'coal' else [n]
    def known(n):
        ks = []
        for m in members(n): ks += scopes[m]['knows']
        return ks
    def trace(n, w):
        out = []; active = True; gates = []
        for x in rel:
            if x[0] == 'stop': active = active and not EV(x[1], w); continue
            kind, e, o, gd = x
            enabled = active if gd is None else (active and EV(gd, w))
            has_tag = (gd is not None) or (not active_static_none(rel, x))
            if o in members(n):
                if has_tag:
                    if kind == 'request': gates.append(len(out))
                    out.append(('tag', enabled))
                out.append(EV(e, w) if enabled else 'PAD')
        return tuple(out), gates
    problems = []
    for n, s in scopes.items():
        K = [tuple(EV(k, w) for k in known(n)) for w in W]
        A = [tuple(EV(a, w) for a in s['allow']) for w in W]
        T = [trace(n, w)[0] for w in W]
        # authority
        seen = {}
        for k, a, t in zip(K, A, T):
            key = (k, a)
            if key in seen and seen[key] != t: problems.append(f"authority {n}"); break
            seen.setdefault(key, t)
        # budget
        cells = collections.defaultdict(set)
        for k, t in zip(K, T): cells[k].add(t)
        if max(len(v) for v in cells.values()) > 2 ** s['budget']: problems.append(f"budget {n} ({max(len(v) for v in cells.values())} > {2**s['budget']})")
        # strategy (individual only)
        if s['kind'] == 'obs':
            gates = trace(n, W[0])[1]
            for gpos in gates:
                d = {}
                for k, t in zip(K, T):
                    key = (k, t[:gpos])
                    if key in d and d[key] != t[gpos]: problems.append(f"strategy {n}"); break
                    d.setdefault(key, t[gpos])
        # preserve
        for p in s['preserve']:
            S = [EV(p, w) for w in W]
            bycell = collections.defaultdict(lambda: collections.defaultdict(set)); allS = collections.defaultdict(set)
            for k, t, v in zip(K, T, S): bycell[k][t].add(v); allS[k].add(v)
            if any(bycell[k][t] != allS[k] for k in bycell for t in bycell[k]): problems.append(f"preserve {n}")
        for cnt, p in s['retain']:
            S = [EV(p, w) for w in W]
            bv = collections.defaultdict(set)
            for k, t, v in zip(K, T, S): bv[(k, t)].add(v)
            if min(len(v) for v in bv.values()) < cnt: problems.append(f"retain {n}")
    return {'ok': not problems, 'why': problems, 'worlds': len(W)}

def active_static_none(rel, x):
    # True if no stop precedes x (then a guard-less release has no tag)
    for y in rel:
        if y is x: return True
        if y[0] == 'stop': return False
    return True

def run(seed, keep_dir=None):
    cfg, assumes, scopes, rel = gen_case(seed)
    pol, prog = render(cfg, assumes, scopes, rel)
    d = tempfile.mkdtemp(dir=keep_dir)
    open(f"{d}/p.rpl", 'w').write(pol); open(f"{d}/p.ras", 'w').write(prog)
    mode = ['--math-int'] if os.environ.get('MATH') == '1' else []
    p = subprocess.run([RC, 'prove', *mode, f"{d}/p.rpl", f"{d}/p.ras"], capture_output=True, text=True, env=ENV, timeout=300)
    o = oracle(cfg, assumes, scopes, rel)
    verdict = {0: 'accept', 1: 'reject'}.get(p.returncode, 'error')
    return verdict, o, d, p.stdout + p.stderr

if __name__ == '__main__':
    start, count = int(sys.argv[1]), int(sys.argv[2])
    base = tempfile.mkdtemp(prefix='arith-', dir=os.environ.get('DIFF_DIR', '/tmp'))
    stats = collections.Counter()
    for seed in range(start, start + count):
        try:
            verdict, o, d, out = run(seed, base)
        except subprocess.TimeoutExpired:
            print(seed, 'TIMEOUT', flush=True); continue
        key = (verdict, o['ok'])
        stats[key] += 1
        if verdict == 'accept' and not o['ok']:
            print(seed, 'UNSOUND?', o['why'], d, flush=True)
        elif verdict == 'reject' and o['ok']:
            print(seed, 'SPURIOUS-REJECT', d, out.strip().splitlines()[0][:200] if out.strip() else '', flush=True)
        elif verdict == 'error':
            print(seed, 'ERROR', d, out.strip()[-300:].replace('\n', ' | '), flush=True)
    print('done', dict(stats), flush=True)
