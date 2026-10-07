# Decode a protobuf message's top-level fields (varint / length-delimited as UTF-8 when printable) from hex on stdin lines "<seq> <kind> <hex>".
import sys
def varint(b, i):
    r = s = 0
    while True:
        c = b[i]; i += 1; r |= (c & 0x7f) << s; s += 7
        if not c & 0x80: return r, i
for line in sys.stdin:
    seq, kind, hx = line.split()
    b = bytes.fromhex(hx); i = 0; out = {}
    while i < len(b):
        key, i = varint(b, i); f, wt = key >> 3, key & 7
        if wt == 0: v, i = varint(b, i)
        elif wt == 2:
            n, i = varint(b, i); v = b[i:i+n]; i += n
            try: v = v.decode()
            except UnicodeDecodeError: v = v.hex()
        elif wt == 1: v = b[i:i+8].hex(); i += 8
        elif wt == 5: v = b[i:i+4].hex(); i += 4
        else: v = '?'; break
        out[f] = v
    print(seq, kind, out)
