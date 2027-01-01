"""Builds the KeePass and 2FAS files in tests/data with other people's libraries, so the tests don't mark their own homework."""
import base64, json, os
from cryptography.hazmat.primitives.ciphers.aead import AESGCM
from cryptography.hazmat.primitives.hashes import SHA256
from cryptography.hazmat.primitives.kdf.pbkdf2 import PBKDF2HMAC
from pykeepass import create_database
D = os.path.join(os.path.dirname(os.path.abspath(__file__)), "data")
KEY = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ"
kf = os.path.join(D, "key.keyx"); open(kf, "wb").write(b"any file at all can be a key file\n")
for name, keyfile in (("logins.kdbx", None), ("with-key-file.kdbx", kf)):
    path = os.path.join(D, name)
    if os.path.exists(path): os.remove(path)
    kp = create_database(path, password="correct horse", keyfile=keyfile)
    g = kp.add_group(kp.root_group, "Personal"); w = kp.add_group(g, "Work")
    kp.add_entry(g, "Google", "matt@gmail.com", "pw-personal", url="https://accounts.google.com/signin")
    work = kp.add_entry(w, "Google", "matt@work.example", "pw-work", url="https://accounts.google.com")
    kp.add_entry(g, "GitHub", "sam", "pw-github", url="https://github.com/login")
    kp.add_entry(g, "Netflix", "matt@gmail.com", "pw-netflix é ✓")
    e = kp.add_entry(g, "KeePassXC style", "a", "pw", otp=f"otpauth://totp/X:a?secret={KEY}&period=30&digits=6&issuer=X")
    e = kp.add_entry(g, "KeePass style", "b", "pw"); e.set_custom_property("TimeOtp-Secret-Base32", KEY); e.set_custom_property("TimeOtp-Length", "8")
    e = kp.add_entry(g, "Reference", "c", "{REF:P@I:%s}" % work.uuid.hex.upper())
    kp.add_entry(g, "No password", "d", "")
    kp.trash_entry(kp.add_entry(g, "Deleted", "e", "pw-deleted"))
    kp.save()
services = [
    dict(name="Google", secret=KEY, updatedAt=1, otp=dict(label="matt@gmail.com", account="matt@gmail.com", issuer="Google", digits=6, period=30, algorithm="SHA1", tokenType="TOTP", source="Link"), order=dict(position=0)),
    dict(name="Google", secret="MFRGGZDFMZTWQ2LK", updatedAt=1, otp=dict(account="matt@work.example", issuer="Google", tokenType="TOTP"), order=dict(position=1)),
    dict(name="GitHub", secret="gezd gnbv gy3t qojq", updatedAt=1, otp=dict(account="", digits=6, period=30, algorithm="SHA1", tokenType="TOTP"), order=dict(position=2)),
    dict(name="Steam", secret=KEY, updatedAt=1, otp=dict(account="matt", digits=5, period=30, algorithm="SHA1", tokenType="STEAM"), order=dict(position=3)),
    dict(name="Old", secret=KEY, updatedAt=1, otp=dict(algorithm="MD5", tokenType="TOTP"), order=dict(position=4)),
]
base = dict(groups=[], updatedAt=1, schemaVersion=4, appVersionCode=5000017, appVersionName="5.3.5", appOrigin="android")
json.dump(dict(services=services, **base), open(os.path.join(D, "plain.2fas"), "w"))
salt, iv = os.urandom(256), os.urandom(12)
key = PBKDF2HMAC(SHA256(), 32, salt, 10000).derive(b"phone password")
b = lambda x: base64.b64encode(x).decode()
sealed = ":".join(map(b, (AESGCM(key).encrypt(iv, json.dumps(services).encode(), None), salt, iv)))
json.dump(dict(services=[], servicesEncrypted=sealed, reference="", **base), open(os.path.join(D, "locked.2fas"), "w"))
