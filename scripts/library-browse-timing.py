#!/usr/bin/env python3
"""Time the library browse and search endpoints of a running Prep Stick.

Usage: python3 scripts/library-browse-timing.py "http://127.0.0.1:<port>/?token=<token>"
Prints a markdown table (median, p95, max of 25 runs after one warm-up). Loopback only.
"""
import http.client, json, statistics, sys, time, urllib.parse
url = urllib.parse.urlparse(sys.argv[1]); token = urllib.parse.parse_qs(url.query)['token'][0]
c = http.client.HTTPConnection(url.hostname, url.port)
def get(path):
    t = time.perf_counter(); c.request('GET', path, headers={'X-Prepstick-Token': token}); r = c.getresponse(); body = r.read(); dt = (time.perf_counter() - t) * 1000
    assert r.status == 200, (path, r.status, body[:200]); return dt, json.loads(body)
_, b = get('/api/library/browse')
pack = max(b['packs'], key=lambda p: p['article_count']); cat = pack['categories'][0]['name']
q = urllib.parse.quote
cases = [
  ('browse index', '/api/library/browse'),
  ('letters, pack', f"/api/library/browse/letters?pack={pack['id']}"),
  ('letters, category', f"/api/library/browse/letters?pack={pack['id']}&category={q(cat)}"),
  ('list, pack first page (100)', f"/api/library/browse/articles?pack={pack['id']}"),
  ('list, pack page 500 rows', f"/api/library/browse/articles?pack={pack['id']}&limit=500"),
  ('list, pack deep offset 40000', f"/api/library/browse/articles?pack={pack['id']}&offset=40000&limit=200"),
  ('list, category + letter', f"/api/library/browse/articles?pack={pack['id']}&category={q(cat)}&letter=M&limit=200"),
  ('list, category deep offset', f"/api/library/browse/articles?pack={pack['id']}&category={q(cat)}&offset=1000&limit=200"),
  ('list, title prefix', f"/api/library/browse/articles?pack={pack['id']}&title=ab&limit=200"),
  ('list, all packs', '/api/library/browse/articles?limit=200'),
  ('list, documents', '/api/library/browse/articles?pack=documents'),
  ('search "water"', '/api/library/search?q=water&limit=50'),
  ('search "first aid bleeding"', '/api/library/search?q=first%20aid%20bleeding&limit=50'),
  ('search "carbon monoxide generator"', '/api/library/search?q=carbon%20monoxide%20generator&limit=50'),
  ('search rare word', '/api/library/search?q=zebrafinch&limit=50'),
  ('search 1-letter prefix typing "w"', '/api/library/search?q=w&limit=50'),
  ('search typing "wat"', '/api/library/search?q=wat&limit=50'),
  ('search typing "wate"', '/api/library/search?q=wate&limit=50'),
  ('article read', None),
]
_, page = get(f"/api/library/browse/articles?pack={pack['id']}&limit=1")
rows = []
for name, path in cases:
    if path is None: path = f"/api/library/articles/{page['articles'][0]['id']}"
    get(path)
    ts = sorted(get(path)[0] for _ in range(25))
    rows.append((name, statistics.median(ts), ts[int(len(ts)*0.95)-1], ts[-1]))
print(f"pack {pack['id']}: {pack['article_count']} articles, {len(pack['categories'])} categories")
print(f"| Request | median ms | p95 ms | max ms |\n|---|---|---|---|")
for n, m, p, x in rows: print(f"| {n} | {m:.1f} | {p:.1f} | {x:.1f} |")
