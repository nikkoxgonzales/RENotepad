"""Make words-en.txt, the English words of View > Auto-complete.

Source: https://github.com/orgtre/google-books-ngram-frequency (ngrams/1grams_english.csv,
1grams_english-fiction.csv, 2grams_english.csv, 2grams_english-fiction.csv), the most
frequent words of the Google Books Ngram Corpus. License of both: CC BY 3.0.
Changes: two lists joined, offensive words and single letters left out, frequencies rounded.

Usage: python make_words.py <folder with the 4 csv files> <file of words to leave out>...
The files to leave out have one word on each line. The one in use:
https://github.com/LDNOOBW/List-of-Dirty-Naughty-Obscene-and-Otherwise-Bad-Words (en)
"""
import collections
import csv
import math
import pathlib
import re
import sys

HEAD = """# Common English words. Google Books Ngram Corpus, CC BY 3.0
# (https://creativecommons.org/licenses/by/3.0/), from the lists of
# https://github.com/orgtre/google-books-ngram-frequency, changed by make_words.py.
"""
ROOTS = re.compile(
    r"^(nigg|fag|fuck|shit|bullshit|cunt|bitch|whor|slut|rape|raping|rapist|bastard|damn|goddam|piss|penis|vagin|porn|nude|sex|homosex|nipple|erecti|orgas|genital|testic|negro|savage|retard|crippl|lesbian|prostitut|brothel|masturb|ejacul|suicid|molest|incest|nazi|hitler|jackass|asshole|arous|naked|breast|horny|thrust)"
    r"|^(cock|cocks|dick|dicks|anal|anus|hell|crap|crappy|ass|asses|arse|boob|boobs|tit|tits|semen|sperm|jap|japs|heathen|heathens|spic|kike|chink|gook|coon|dyke|homo|tranny|hooker|hookers|redskin|midget|gypsy|gypsies|oriental|orientals|squaw|darky|moron|idiot|idiots)$"
)


def level(p):
    return chr(33 + min(93, max(0, round(-5 * math.log2(p)))))


folder = pathlib.Path(sys.argv[1])
bad = {w.strip().lower() for f in sys.argv[2:] for w in open(f, encoding="utf-8")}
one, pair = collections.Counter(), collections.Counter()
for name, weight in (("english", 0.6), ("english-fiction", 0.4)):
    rows = list(csv.DictReader(open(folder / f"1grams_{name}.csv", encoding="utf-8")))
    share = {r["ngram"]: float(r["freq"]) for r in rows}
    total = share["the"] / 0.051
    for w, f in share.items():
        one[w] += weight * f / total
    for r in csv.DictReader(open(folder / f"2grams_{name}.csv", encoding="utf-8")):
        a, b = r["ngram"].split(" ")[:2]
        if a in share:
            pair[a, b] += weight * float(r["freq"]) / share[a]

words = {}
for w, p in one.items():
    key = w.lower()
    if not re.fullmatch(r"[a-z]{2,30}", key) or w[1:] != key[1:] or key in bad or ROOTS.search(key):
        continue
    old = words.get(key, (0, True))
    words[key] = (old[0] + p, old[1] and w[0].isupper())
top = max(p for p, _ in words.values())
out, last = [HEAD], ""
for key in sorted(words):
    p, name = words[key]
    n = 0
    while n < min(len(key), len(last)) and key[n] == last[n]:
        n += 1
    out.append(f"{chr(48 + n)}{' ' if name else ''}{key[n:]}{level(p / top)}\n")
    last = key
out.append("\n")
nexts = collections.defaultdict(list)
for (a, b), p in pair.items():
    # A short word is never offered: it only tells that a longer one is less sure.
    if a.lower() in words and b.lower() in words and len(b) > 2:
        nexts[a.lower()].append(b.lower() + level(min(1, p)))
for a in sorted(nexts):
    out.append(" ".join([a, *sorted(nexts[a])]) + "\n")
data = "".join(out).encode()
(pathlib.Path(__file__).parent / "words-en.txt").write_bytes(data)
print(len(words), "words,", sum(map(len, nexts.values())), "pairs,", len(data), "bytes")
