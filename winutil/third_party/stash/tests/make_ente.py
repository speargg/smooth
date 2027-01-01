"""Builds an Ente Auth export with libsodium itself (PyNaCl), the library Ente uses."""
import base64, json, os, sys, urllib.parse
from nacl import bindings as n, pwhash
D = os.path.join(os.path.dirname(os.path.abspath(__file__)), "data")
KEY = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ"
show = lambda **k: urllib.parse.quote_plus(json.dumps(dict(pinned=False, trashed=False, lastUsedAt=0, tapCount=0, tags=[], note="", position=0) | k))
links = [
    f"otpauth://totp/Google:matt@gmail.com?algorithm=SHA1&digits=6&issuer=Google&period=30&secret={KEY}&codeDisplay={show(pinned=True, note='a & b')}",
    f"otpauth://totp/AT&T:sam#1?algorithm=SHA256&digits=8&issuer=AT%26T&period=60&secret={KEY}",
    f"otpauth://steam/Steam:matt?algorithm=SHA1&digits=5&issuer=Steam&period=30&secret={KEY}&codeDisplay={show()}",
    f"otpauth://totp/Binned:old?algorithm=SHA1&digits=6&issuer=Binned&period=30&secret={KEY}&codeDisplay={show(trashed=True)}",
]
def export(name, links, mem, ops, password=b"export password"):
    text = "".join(l + "\n" for l in links).encode()
    salt = os.urandom(16)
    key = pwhash.argon2id.kdf(32, password, salt, opslimit=ops, memlimit=mem)
    state = n.crypto_secretstream_xchacha20poly1305_state()
    header = n.crypto_secretstream_xchacha20poly1305_init_push(state, key)
    data = n.crypto_secretstream_xchacha20poly1305_push(state, text, None, n.crypto_secretstream_xchacha20poly1305_TAG_FINAL)
    b = lambda x: base64.b64encode(x).decode()
    json.dump(dict(version=1, kdfParams=dict(memLimit=mem, opsLimit=ops, salt=b(salt)), encryptedData=b(data), encryptionNonce=b(header)), open(name, "w"))
if len(sys.argv) > 1:  # the settings Ente really uses, too slow for every test run
    export(sys.argv[1], links, 1 << 30, 4)
else:
    open(os.path.join(D, "ente-plain.txt"), "w").write("".join(l + "\n" for l in links))
    export(os.path.join(D, "ente-locked.json"), links, 8 << 20, 1)
    # Every length around a block, since the padding is unusual.
    for extra in range(17):
        export(os.path.join(D, f"ente-pad-{extra}.json"), [links[0] + "&x=" + "y" * extra], 8 << 20, 1)
