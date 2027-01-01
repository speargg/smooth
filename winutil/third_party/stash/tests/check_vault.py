"""Opens a vault with other people's code, following only the description at the top of src/vault.rs.
Usage: check_vault.py <file> <password>. Needs argon2-cffi and pynacl. Prints everything in it, so not for real files."""
import hashlib, hmac, json, struct, sys
from argon2.low_level import Type, hash_secret_raw
from nacl.bindings import crypto_aead_xchacha20poly1305_ietf_decrypt as decrypt

with open(sys.argv[1], "rb") as file:
    data = file.read()
magic, salt, memory, passes, lanes, length = struct.unpack_from("<8s16s4I", data)
assert magic == b"VAULT\0\0\x02"
master = hash_secret_raw(sys.argv[2].encode(), salt, passes, memory, lanes, 32, Type.ID)
header, codes, passwords = data[:36], data[40:40 + length], data[40 + length:]

def part(sealed, name):
    return decrypt(sealed[24:], header + name, sealed[:24], hmac.new(master, name, hashlib.sha256).digest())

plain = part(codes, b"vault codes")
assert plain[:32] == hashlib.sha256(passwords).digest()
print(json.dumps([json.loads(plain[32:]), json.loads(part(passwords, b"vault passwords"))], ensure_ascii=False, indent=1))
