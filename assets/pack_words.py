"""Make words-web.bin, the English words of View > Auto-complete in text files.

Source: web-prior.bin.zst of https://github.com/can1357/oh-my-pi (crates/predict/data, MIT
license, made there by build-web-prior.ts) from the word and word pair counts of Peter Norvig,
https://norvig.com/ngrams/ (MIT license), which come from the Google Web Trillion Word Corpus.
Changes: packed for a plain deflate, and coarse words marked (src/ngram/web.rs reads it).

Usage: uv run --with zstandard pack_words.py <web-prior.bin.zst> <file of coarse words>...
The files of coarse words have one word on each line. The one in use:
https://github.com/LDNOOBW/List-of-Dirty-Naughty-Obscene-and-Otherwise-Bad-Words (en)
"""
import pathlib
import re
import struct
import sys
import zlib

import zstandard

ROOTS = re.compile(
    r"^(nigg|fag|fuck|shit|bullshit|cunt|bitch|whor|slut|rape|raping|rapist|bastard|damn|goddam|piss|penis|vagin|porn|nude|sex|homosex|nipple|erecti|orgas|genital|testic|negro|savage|retard|crippl|lesbian|prostitut|brothel|masturb|ejacul|suicid|molest|incest|nazi|hitler|jackass|asshole|arous|naked|breast|horny|thrust)"
    r"|^(cock|cocks|dick|dicks|anal|anus|hell|crap|crappy|ass|asses|arse|boob|boobs|tit|tits|semen|sperm|jap|japs|heathen|heathens|spic|kike|chink|gook|coon|dyke|homo|tranny|hooker|hookers|redskin|midget|gypsy|gypsies|oriental|orientals|squaw|darky|moron|idiot|idiots)$"
)

raw = zstandard.ZstdDecompressor().decompress(pathlib.Path(sys.argv[1]).read_bytes(), max_output_size=1 << 26)
bad = {w.strip().lower() for f in sys.argv[2:] for w in open(f, encoding="utf-8")}
assert raw[:4] == b"PIWP" and struct.unpack_from("<I", raw, 4)[0] == 1
words, extra, contexts, rows = struct.unpack_from("<4I", raw, 8)
at = 32


def take(size):
    global at
    at += size
    return raw[at - size : at]


def planes(b):
    """The first byte of each number, then each second byte, and so on."""
    return b"".join(b[i::4] for i in range(4))


def varints(b, ascending=False):
    out, last = bytearray(), 0
    for (x,) in struct.iter_unpack("<I", b):
        x, last = (x - last, x) if ascending else (x, x)
        while x > 127:
            out.append(x & 127 | 128)
            x >>= 7
        out.append(x)
    return bytes(out)


def front(lines):
    """For each word the bytes that it shares with the word before, and the rest."""
    same, rest, last = bytearray(), bytearray(), b""
    for w in lines:
        n = 0
        while n < min(len(w), len(last), 255) and w[n] == last[n]:
            n += 1
        same.append(n)
        rest += w[n:] + b"\n"
        last = w
    return bytes(same), bytes(rest)


counts, in_dict, context = take(4 * words), take((words + 7) // 8), take(4 * contexts)
followers, deltas, pair_counts = take(4 * contexts), take(4 * rows), take(4 * rows)
lines = raw[at:].split(b"\n")
listed, others = lines[:words], lines[words : words + extra]
coarse = bytearray((words + 7) // 8)
for i, w in enumerate(listed):
    word = w.decode()
    if word in bad or ROOTS.search(word):
        coarse[i >> 3] |= 1 << (i & 7)
(same_a, rest_a), (same_b, rest_b) = front(listed), front(others)
data = b"".join([
    struct.pack("<4I", words, extra, contexts, rows), raw[24:32],
    planes(counts), in_dict, bytes(coarse), varints(context, True), varints(followers), varints(deltas), planes(pair_counts),
    same_a, same_b, rest_a, rest_b,
])
z = zlib.compressobj(9, zlib.DEFLATED, -15, 9)
packed = z.compress(data) + z.flush()
(pathlib.Path(__file__).parent / "words-web.bin").write_bytes(struct.pack("<I", len(data)) + packed)
print(words, "words,", rows, "pairs,", sum(b.bit_count() for b in coarse), "coarse,", len(data), "->", len(packed), "bytes")
