"""Builds google.txt, a Google Authenticator style export, with Google's protobuf library."""
import base64, os, urllib.parse
from google.protobuf import descriptor_pb2, descriptor_pool, message_factory
f = descriptor_pb2.FileDescriptorProto(name="m.proto", syntax="proto3")
p = f.message_type.add(name="P")
for i, (n, t) in enumerate([("secret", 12), ("name", 9), ("issuer", 9), ("algorithm", 5), ("digits", 5), ("type", 5), ("counter", 3)], 1):
    p.field.add(name=n, number=i, type=t, label=1)
m = f.message_type.add(name="M")
m.field.add(name="otp", number=1, type=11, label=3, type_name=".P")
for i, n in enumerate(["version", "batch_size", "batch_index", "batch_id"], 2):
    m.field.add(name=n, number=i, type=5, label=1)
pool = descriptor_pool.DescriptorPool(); pool.Add(f)
M = message_factory.GetMessageClass(pool.FindMessageTypeByName("M"))
key = b"12345678901234567890"
msg = M(version=1, batch_size=3, batch_index=1, batch_id=-12345)
msg.otp.add(secret=key, name="GitHub:sam", issuer="GitHub", algorithm=1, digits=1, type=2)
msg.otp.add(secret=bytes(range(200, 232)), name="ops", issuer="ACME", algorithm=2, digits=2, type=2)
msg.otp.add(secret=key, name="old", issuer="Bank", algorithm=1, digits=1, type=1, counter=7)
msg.otp.add(secret=key, name="odd", issuer="MD5", algorithm=4, digits=1, type=2)
data = urllib.parse.quote(base64.b64encode(msg.SerializeToString()).decode(), safe="")
open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "google.txt"), "w").write("otpauth-migration://offline?data=" + data + "\n")
