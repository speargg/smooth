"""Writes the made-up exports in tests/data/bring, with nothing from the app itself: python3 tests/make_bring.py
Needs pykeepass, cryptography and argon2-cffi. Encrypted files come out different every time, which is fine."""

import base64, csv, hashlib, hmac, io, json, os, struct, zipfile, zlib
from cryptography.hazmat.primitives.ciphers import Cipher, algorithms, modes
from cryptography.hazmat.primitives.ciphers.aead import AESGCM
from cryptography.hazmat.primitives.kdf.scrypt import Scrypt
from argon2.low_level import hash_secret_raw, Type

HERE = os.path.join(os.path.dirname(os.path.abspath(__file__)), "data", "bring")
PASSWORDS = [
    'comma, "quote" and \\back\\slash\\',
    "  spaces either end  ",
    "two\nlines and a\ttab",
    "&amp; & <b> &lt;",
    "'=@+;:|~#",
    "日本語🔑ñ",
    '"',
    "@at 'first",
]
KEY = "JBSWY3DPEHPK3PXP"
LINK = f"otpauth://totp/Whatever:else?secret={KEY}&issuer=Whatever&algorithm=SHA256&digits=8&period=60"
LOGINS = [
    dict(title=f"Site {i}", user=f"sam{i}", password=p, url=f"https://site{i}.example.com/login", notes="", totp="")
    for i, p in enumerate(PASSWORDS)
]
LOGINS[0].update(notes='First line, with a comma\nsecond "line"', totp=LINK)
CHANGED = 1700000000  # 2023-11-14T22:13:20Z
LOCK = "correct horse"


def save(name, data):
    with open(os.path.join(HERE, name), "wb") as f:
        f.write(data if isinstance(data, bytes) else data.encode())


def table(header, row, quote=csv.QUOTE_MINIMAL, end="\n", sep=",", extra=()):
    out = io.StringIO()
    writer = csv.writer(out, quoting=quote, lineterminator=end, delimiter=sep)
    if header:
        writer.writerow(header)
    for i, login in enumerate(LOGINS):
        writer.writerow(row(i, login))
    for line in extra:
        writer.writerow(line)
    return out.getvalue()


# ---- CSV

save("expected.json", json.dumps(LOGINS, ensure_ascii=False, indent=1))
save("chrome.csv", table(["name", "url", "username", "password", "note"], lambda i, l: [l["title"], l["url"], l["user"], l["password"], l["notes"]], end="\r\n"))
save("firefox.csv", table(
    ["url", "username", "password", "httpRealm", "formActionOrigin", "guid", "timeCreated", "timeLastUsed", "timePasswordChanged"],
    lambda i, l: [l["url"], l["user"], l["password"], "", l["url"], "{d61e37fa-2bc4-469a-bd66-41fd3b0005e0}", "1600000000000", "1600000000000", f"{CHANGED}000"],
    quote=csv.QUOTE_ALL, end="\r\n", extra=[["chrome://FirefoxAccounts", "abc", '{"version":1}', "", "", "{x}", "1", "1", "1"]]))
save("apple.csv", table(["Title", "URL", "Username", "Password", "Notes", "OTPAuth"],
     lambda i, l: [f'{l["title"]} ({l["user"]})', l["url"], l["user"], l["password"], l["notes"], l["totp"]]))
save("bitwarden.csv", table(
    ["folder", "favorite", "type", "name", "notes", "fields", "reprompt", "login_uri", "login_username", "login_password", "login_totp"],
    lambda i, l: ["Work/Servers", "", "login", l["title"], l["notes"], "", "0", l["url"], l["user"], l["password"], l["totp"]],
    extra=[["", "", "note", "A note", "Some text", "PIN: 1234", "0", "", "", "", ""],
           ["", "", "login", "Two places", "", "", "0", "https://a.example.com,https://b.example.com/?x=1", "sam", "pw", ""]]))
save("bitwarden-authenticator.csv", f"folder,favorite,type,name,login_uri,login_totp\n,,1,GitHub,,{KEY}\n")
last = lambda i, l: [l["url"], l["user"], l["password"], l["totp"], l["notes"], l["title"], "Work\\Servers", "0"]
last_header = ["url", "username", "password", "totp", "extra", "name", "grouping", "fav"]
save("lastpass.csv", table(last_header, last, extra=[
    ["http://sn", "", "", "", "Just a note", "A note", "", "0"],
    ["http://sn", "", "", "", "NoteType:Credit Card\nNumber:4242", "A card", "", "0"],
    ["http://sn", "", "", "", "NoteType:Address\nFirst Name:Sam", "Me", "", "0"]]))
save("lastpass-web.csv", table(last_header, last).replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;"))
dash = lambda i, l: [l["user"], "", "", l["title"], l["password"], l["notes"], l["url"], "Work", l["totp"]]
dash_header = ["username", "username2", "username3", "title", "password", "note", "url", "category", "otpUrl"]
save("dashlane.csv", table(dash_header, dash))
proton_header = ["type", "name", "url", "autofillUrls", "email", "username", "password", "note", "totp", "createTime", "modifyTime", "vault"]
save("protonpass.csv", table(proton_header,
     lambda i, l: ["login", l["title"], l["url"], json.dumps([{"url": l["url"], "mode": 0}]), "", l["user"], l["password"], l["notes"], l["totp"], "1600000000", str(CHANGED), "Personal"],
     extra=[["creditCard", "A card", "", "", "", "", "", '{"number":"4242"}', "", "1600000000", "1600000000", "Personal"],
            ["note", "A note", "", "", "", "", "", "Some text", "", "1600000000", "1600000000", "Personal"]], end="\r\n"))
nord = ["name", "url", "additional_urls", "username", "password", "note", "cardholdername", "cardnumber", "cvc", "pin", "expirydate", "zipcode", "folder",
        "full_name", "phone_number", "email", "address1", "address2", "city", "country", "state", "type", "custom_fields"]
blank = [""] * len(nord)
save("nordpass.csv", table(nord,
     lambda i, l: [l["title"], l["url"], '["https://other.example.com"]' if i == 1 else "", l["user"], l["password"], l["notes"]] + [""] * 6 + ["Work"] + [""] * 8 + ["password", '[{"label":"PIN","type":"hidden","value":"1234"}]' if i == 1 else ""],
     extra=[["Work"] + blank[:20] + ["folder", ""], ["Visa"] + blank[:6] + ["4242"] + blank[:13] + ["credit_card", ""], ["Me"] + blank[:20] + ["identity", ""]]))
again = lambda text: '"' + text.replace('"', '""') + '"' if set(text) & set('",\n') else text
robo = lambda text: "'" + text if text[:1] in ("'", "@") else text
save("roboform.csv", "\ufeff" + table(["Name", "Url", "MatchUrl", "Login", "Pwd", "Note", "Folder", "RfFieldsV2"],
     lambda i, l: [l["title"], l["url"], l["url"], robo(l["user"]), robo(l["password"]), l["notes"], "/Work/Servers", f'User ID$,,,txt,{robo(l["user"])}', f'Password$,,,pwd,{again(robo(l["password"]))}']
     + ([f"TOTP KEY$,,,txt,{KEY}"] if l["totp"] else []) + (["Branch,,,txt,North, by the river"] if i == 1 else [])))
save("keeper.csv", table(None, lambda i, l: ["Work\\Servers", l["title"], l["user"], l["password"], l["url"], l["notes"], ""] + (["TFC:Keeper", l["totp"]] if l["totp"] else []) + (["PIN", "1234"] if i == 1 else []), quote=csv.QUOTE_ALL))
save("zoho.csv", table(["Password Name", "Description", "Password URL", "SecretData", "Notes", "CustomData", "Tags", "Classification", "Favorite", "TOTP", "Folder Name"],
     lambda i, l: [l["title"], "", l["url"], f'SecretType:Web Account\nUser Name:{l["user"]}\nPassword:{l["password"]}\n', l["notes"], "", "", "E", "0", l["totp"].replace("totp/Whatever:else?", "totp?"), "Work"]))
save("onepassword.csv", table(["Title", "Url", "Username", "Password", "OTPAuth", "Favorite", "Archived", "Tags", "Notes"],
     lambda i, l: [l["title"], l["url"], l["user"], l["password"], l["totp"], "false", "true" if i == 1 else "false", "Work", l["notes"]], quote=csv.QUOTE_ALL))
save("keepassxc.csv", table(["Group", "Title", "Username", "Password", "URL", "Notes", "TOTP", "Icon", "Last Modified", "Created"],
     lambda i, l: ["Passwords/Work" if i else "Passwords", l["title"], l["user"], l["password"], l["url"], l["notes"], l["totp"], "0", "2023-11-14T22:13:20Z", "2020-01-01T00:00:00Z"],
     quote=csv.QUOTE_ALL, extra=[["Passwords/Recycle Bin", "Old", "sam", "gone", "", "", "", "0", "", ""]]))
kp1 = lambda text: '"' + text.replace("\\", "\\\\").replace('"', '\\"') + '"'
save("keepass1.csv", "\r\n".join(",".join(map(kp1, row)) for row in [["Account", "Login Name", "Password", "Web Site", "Comments"]] + [[l["title"], l["user"], l["password"], l["url"], l["notes"]] for l in LOGINS]) + "\r\n")
save("anyone.csv", table(["My Site", "User Name", "PASSWORD", "Web-Site", "Remarks", "2FA"], lambda i, l: [l["title"], l["user"], l["password"], l["url"], l["notes"], l["totp"]]).replace("My Site", "Account", 1).replace("Remarks", "Comments", 1))
save("semicolons-utf16.csv", b"\xff\xfe" + table(["Name", "Login", "Kennwort", "URL", "Notizen", "OTP"], lambda i, l: [l["title"], l["user"], l["password"], l["url"], l["notes"], l["totp"]], sep=";", end="\r\n").encode("utf-16-le"))
save("tabs.tsv", table(["title", "username", "password", "url", "notes", "totp"], lambda i, l: [l["title"], l["user"], l["password"], l["url"], l["notes"], l["totp"]], sep="\t"))
save("no-headings.csv", table(None, lambda i, l: [l["title"], l["url"], l["user"], l["password"]]))
enpass_row = lambda i, l: [l["title"], "Username", l["user"], "*Password", l["password"], "Website", l["url"], "ADDITIONAL DETAILS", "", "One-time code", l["totp"]] + ([l["notes"]] if l["notes"] else [])
save("enpass.csv", table(None, enpass_row, quote=csv.QUOTE_ALL, extra=[["Visa", "Cardholder", "Sam", "*Number", "4242", "*CVC", "123"]]))

# ---- JSON

bitwarden = {
    "encrypted": False,
    "folders": [{"id": "f1", "name": "Work/Servers"}],
    "items": [{"id": str(i), "folderId": "f1", "type": 1, "name": l["title"], "notes": l["notes"] or None, "fields": [{"name": "PIN", "value": "1234", "type": 1}] if i == 1 else [],
               "revisionDate": "2023-11-14T22:13:20.000Z", "deletedDate": None, "collectionIds": None,
               "login": {"uris": [{"match": None, "uri": l["url"]}], "username": l["user"], "password": l["password"], "totp": l["totp"] or None,
                         "fido2Credentials": [{"credentialId": "x"}] if i == 2 else []}} for i, l in enumerate(LOGINS)]
    + [{"type": 2, "name": "A note", "notes": "Some text", "secureNote": {"type": 0}},
       {"type": 3, "name": "A card", "card": {"number": "4242"}}, {"type": 3, "name": "Another", "card": {"number": "4242"}},
       {"type": 4, "name": "Me", "identity": {"firstName": "Sam"}},
       {"type": 1, "name": "Old", "deletedDate": "2023-01-01T00:00:00.000Z", "login": {"password": "gone"}},
       {"type": 1, "name": "GitHub", "login": {"username": "sam", "totp": "steam://" + KEY}}],
}
save("bitwarden.json", json.dumps(bitwarden, indent=2))
save("bitwarden-account.json", json.dumps({"encrypted": True, "encKeyValidation_DO_NOT_EDIT": "2.a|b|c", "folders": [], "items": []}))


def bitwarden_locked(kind):
    salt = base64.b64encode(os.urandom(16)).decode()
    head = {"encrypted": True, "passwordProtected": True, "salt": salt}
    if kind == "pbkdf2":
        head.update(kdfType=0, kdfIterations=5000)
        key = hashlib.pbkdf2_hmac("sha256", LOCK.encode(), salt.encode(), 5000, 32)
    else:
        head.update(kdfType=1, kdfIterations=2, kdfMemory=16, kdfParallelism=2)
        key = hash_secret_raw(LOCK.encode(), hashlib.sha256(salt.encode()).digest(), 2, 16 * 1024, 2, 32, Type.ID)
    enc, mac = (hmac.new(key, name + b"\x01", "sha256").digest() for name in (b"enc", b"mac"))

    def seal(text):
        data = text.encode()
        data += bytes([16 - len(data) % 16]) * (16 - len(data) % 16)
        iv = os.urandom(16)
        box = Cipher(algorithms.AES(enc), modes.CBC(iv)).encryptor()
        sealed = box.update(data) + box.finalize()
        check = hmac.new(mac, iv + sealed, "sha256").digest()
        return "2." + "|".join(base64.b64encode(b).decode() for b in (iv, sealed, check))

    return json.dumps({**head, "encKeyValidation_DO_NOT_EDIT": seal("whatever"), "data": seal(json.dumps(bitwarden))})


save("bitwarden-locked.json", bitwarden_locked("pbkdf2"))
save("bitwarden-locked-argon2.json", bitwarden_locked("argon2"))

one_field = lambda title, id, value: {"title": title, "id": id, "value": value, "guarded": False}
one = {"accounts": [{"attrs": {"accountName": "Sam"}, "vaults": [{"attrs": {"name": "Personal", "type": "P"}, "items": [
    {"uuid": str(i), "createdAt": 1600000000, "updatedAt": CHANGED, "state": "archived" if i == 1 else "active", "categoryUuid": "001",
     "details": {"loginFields": [{"value": l["user"], "name": "username", "fieldType": "T", "designation": "username"}, {"value": l["password"], "name": "password", "fieldType": "P", "designation": "password"}],
                 "notesPlain": l["notes"], "passwordHistory": [{"value": "older", "time": 1}] if i == 2 else [],
                 "sections": [{"title": "", "fields": [one_field("one-time password", "TOTP_x", {"totp": l["totp"]}), one_field("PIN", "x", {"concealed": "1234" if i == 1 else ""})]}]},
     "overview": {"title": l["title"], "url": l["url"], "urls": [{"label": "website", "url": l["url"]}], "tags": ["Work"]}} for i, l in enumerate(LOGINS)]
    + [{"categoryUuid": "002", "state": "active", "details": {"sections": []}, "overview": {"title": "Visa"}},
       {"categoryUuid": "106", "state": "active", "details": {"sections": []}, "overview": {"title": "Passport"}},
       {"categoryUuid": "006", "state": "active", "details": {"documentAttributes": {"fileName": "a.txt", "documentId": "abc", "decryptedSize": 5}}, "overview": {"title": "a.txt"}},
       {"categoryUuid": "110", "state": "active", "updatedAt": CHANGED, "overview": {"title": "Server"}, "details": {"notesPlain": "", "sections": [{"title": "Admin", "fields": [
           one_field("username", "username", {"string": "root"}), one_field("password", "password", {"concealed": "toor"}), one_field("since", "x", {"date": 1706659200})]}]}}]}]}]}


def zipped(files):
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
        for name, data in files:
            z.writestr(name, data)
    return out.getvalue()


save("onepassword.1pux", zipped([("export.attributes", '{"version":3}'), ("export.data", json.dumps(one, ensure_ascii=False)), ("files/abc__a.txt", "hello")]))

proton = {"encrypted": False, "version": "1.30", "userId": "x", "vaults": {
    "a": {"name": "Personal", "folders": [{"folderId": "2", "parentFolderId": "1", "name": "Servers"}, {"folderId": "1", "parentFolderId": None, "name": "Work"}], "items": [
        {"itemId": str(i), "folderId": "2", "state": 1, "modifyTime": CHANGED, "createTime": 1600000000, "aliasEmail": None, "data": {"type": "login", "metadata": {"name": l["title"], "note": l["notes"]},
            "extraFields": [{"fieldName": "PIN", "type": "hidden", "data": {"content": "1234"}}] if i == 1 else [],
            "content": {"itemEmail": "", "itemUsername": l["user"], "password": l["password"], "urls": [l["url"]], "autofillUrls": [{"url": l["url"], "mode": 0}], "totpUri": l["totp"], "passkeys": [{"keyId": "x"}] if i == 2 else []}}}
        for i, l in enumerate(LOGINS)]},
    "b": {"name": "Second", "items": [
        {"state": 1, "data": {"type": "creditCard", "metadata": {"name": "Visa"}, "content": {}}}, {"state": 1, "data": {"type": "identity", "metadata": {"name": "Me"}, "content": {}}},
        {"state": 2, "data": {"type": "login", "metadata": {"name": "Old"}, "content": {"password": "gone"}}},
        {"state": 1, "aliasEmail": "me.x@passmail.net", "data": {"type": "alias", "metadata": {"name": "Alias", "note": ""}, "content": {}}}]}}}
save("protonpass.json", json.dumps(proton))
save("protonpass.zip", zipped([("Proton Pass/", ""), ("Proton Pass/data.json", json.dumps(proton)), ("Proton Pass/files/photo.png", "x")]))
save("protonpass.pgp", "-----BEGIN PGP MESSAGE-----\n\nwy4ECQMIlb3/1ZSSXaL/k7U3dQpWHUxEdAVx\n-----END PGP MESSAGE-----\n")
save("dashlane.zip", zipped([
    ("securenotes.csv", "title,note\nA note,Some text"), ("credentials.csv", table(dash_header, dash)), ("ids.csv", "type,number,name,issue_date,expiration_date,place_of_issue,state\npassport,123,Sam,,,,\n"),
    ("payments.csv", "type,account_name,account_holder,cc_number,code,expiration_month,expiration_year,routing_number,account_number,country,issuing_bank,note,name\npayment_card,Sam,,4242,123,01,2030,,,AU,,,\nbank,Sam,Sam,,,,,1,2,AU,,,\n"),
    ("personalInfo.csv", "type,title,first_name,middle_name,last_name,login,date_of_birth,place_of_birth,email,email_type,item_name,phone_number,address,country,state,city,zip,address_recipient,address_building,address_apartment,address_floor,address_door_code,job_title,url\n")]))

pass_field = lambda type, value, label, **more: {"type": type, "value": value, "label": label, "deleted": 0, "sensitive": 0, **more}
save("enpass.json", json.dumps({"folders": [{"uuid": "a", "parent_uuid": "b", "title": "Servers"}, {"uuid": "b", "parent_uuid": "", "title": "Work"}], "items": [
    {"uuid": str(i), "title": l["title"], "note": l["notes"], "category": "login", "template_type": "login.default", "archived": 0, "trashed": 0, "updated_at": CHANGED, "folders": ["a"], "fields": [
        pass_field("email", "sam@example.com" if i == 1 else "", "E-mail"), pass_field("username", l["user"], "Username"), pass_field("password", l["password"], "Password", sensitive=1),
        pass_field("url", l["url"], "Website"), pass_field("section", "", "ADDITIONAL DETAILS"), pass_field("totp", l["totp"], "One-time code")]} for i, l in enumerate(LOGINS)]
    + [{"title": "Visa", "category": "creditcard", "template_type": "creditcard.default", "trashed": 0, "fields": [], "attachments": [{"name": "a", "data": "x"}]},
       {"title": "Old", "category": "login", "template_type": "login.default", "trashed": 1, "fields": []}]}))

keeper = lambda i, l: {"uid": str(i), "$type": "login", "title": l["title"], "login": l["user"], "password": l["password"], "login_url": l["url"], "notes": l["notes"], "last_modified": CHANGED,
                       "folders": [{"folder": "Work\\Servers"}], "custom_fields": {**({"$oneTimeCode::1": l["totp"]} if l["totp"] else {}), **({"$text:Security question:1": "Dog?", "PIN": "1234"} if i == 1 else {})}}
save("keeper.json", json.dumps({"shared_folders": [], "records": [keeper(i, l) for i, l in enumerate(LOGINS)]
     + [{"title": "Visa", "$type": "bankCard", "custom_fields": {"$paymentCard::1": {"cardNumber": "4242"}}}, {"title": "a file", "$type": "file"}]}))
save("list.json", json.dumps([{"site": l["title"], "username": l["user"], "password": l["password"], "website": l["url"], "notes": l["notes"], "totp": l["totp"]} for l in LOGINS]))

# ---- KeePass

from pykeepass import create_database
from datetime import datetime, timezone

path = os.path.join(HERE, "keepass.kdbx")
base = create_database(path, password=LOCK)
work = base.add_group(base.root_group, "Work")
servers = base.add_group(work, "Servers")
first = None
for i, l in enumerate(LOGINS):
    entry = base.add_entry(servers, l["title"], l["user"], l["password"], url=l["url"], notes=l["notes"], otp=l["totp"] or None)
    first = first or entry
    if i == 1:
        entry.set_custom_property("PIN", "1234")
        entry.add_attachment(base.add_binary(b"hello"), "a.txt")
        entry.add_attachment(base.add_binary(b"again"), "b.txt")
    if i == 2:
        entry.save_history()
        entry.password = "older"
        entry.save_history()
        entry.password = l["password"]
    entry.mtime = datetime(2023, 11, 14, 22, 13, 20, tzinfo=timezone.utc)
pointer = base.add_entry(work, "Same as Site 0", "x", "{REF:P@I:%s}" % first.uuid.hex.upper())
pointer.username = "me, {REF:U@I:%s}" % first.uuid.hex.upper()
counter = base.add_entry(work, "Counter", "sam", "")
counter.set_custom_property("HmacOtp-Secret-Base32", KEY)
counter.set_custom_property("HmacOtp-Counter", "7")
old = base.add_entry(work, "Old", "sam", "gone")
base.trash_entry(old)
base.save()

from xml.sax.saxutils import escape


def xml_entry(fields, id, more=""):
    strings = "".join(f'<String><Key>{escape(k)}</Key><Value ProtectInMemory="True">{escape(v)}</Value></String>' if v else f"<String><Key>{escape(k)}</Key><Value /></String>" for k, v in fields.items())
    return f"<Entry><UUID>{base64.b64encode(id).decode()}</UUID><Times><LastModificationTime>2023-11-14T22:13:20Z</LastModificationTime></Times>{strings}{more}</Entry>"


entries = "\r\n".join(xml_entry({"Notes": l["notes"], "Password": l["password"], "Title": l["title"], "URL": l["url"], "UserName": l["user"], **({"otp": l["totp"]} if l["totp"] else {}), **({"PIN": "1234"} if i == 1 else {})}, bytes([i] * 16),
    '<Binary><Key>a.txt</Key><Value Ref="0" /></Binary>' if i == 1 else "<History>" + xml_entry({"Title": "x", "Password": "older"}, bytes(16)) + "</History>" if i == 2 else "") for i, l in enumerate(LOGINS))
bin_id = base64.b64encode(b"\x09" * 16).decode()
save("keepass.xml", f"""<?xml version="1.0" encoding="utf-8" standalone="yes"?>
<KeePassFile><Meta><Generator>KeePass</Generator><RecycleBinEnabled>True</RecycleBinEnabled><RecycleBinUUID>{bin_id}</RecycleBinUUID></Meta>
<Root><Group><UUID>{base64.b64encode(b"r" * 16).decode()}</UUID><Name>Passwords</Name>
<Group><UUID>{base64.b64encode(b"w" * 16).decode()}</UUID><Name>Work</Name><Group><UUID>{base64.b64encode(b"s" * 16).decode()}</UUID><Name>Servers</Name>{entries}</Group></Group>
<Group><UUID>{bin_id}</UUID><Name>Recycle Bin</Name>{xml_entry({"Title": "Old", "Password": "gone"}, b"o" * 16)}</Group>
</Group><DeletedObjects /></Root></KeePassFile>""")

# ---- Kaspersky and lists kept by hand (one line each, so no password with a line break)

save("kaspersky.txt", "Websites\n\n" + "".join(f'Website name: {l["title"]}\nWebsite URL: {l["url"]}\nLogin name: \nLogin: {l["user"]}\nPassword: {l["password"]}\nComment: {l["notes"]}\n\n---\n\n' for l in LOGINS if "\n" not in l["password"])
     + "Applications\n\nApplication: An app\nLogin name: Me\nLogin: sam\nPassword: pw\nComment: \n\n---\n\nNotes\n\nName: A note\nText: line 1\nline 2\n\n---\n")

# ---- Code apps

codes = [("GitHub", "sam", "SHA1", 6, 30), ("Example", "sam@example.com", "SHA512", 8, 60)]
aegis = {"version": 3, "groups": [], "entries": [{"type": "totp", "uuid": "x", "name": n, "issuer": s, "note": "", "info": {"secret": KEY, "algo": a, "digits": d, "period": p}} for s, n, a, d, p in codes]
         + [{"type": "steam", "name": "sam", "issuer": "Steam", "note": "Main one", "info": {"secret": KEY, "algo": "SHA1", "digits": 5, "period": 30}},
            {"type": "yandex", "name": "sam", "issuer": "Yandex", "note": "", "info": {"secret": KEY, "algo": "SHA256", "digits": 8, "period": 30, "pin": "1"}}]}
save("aegis.json", json.dumps({"version": 1, "header": {"slots": None, "params": None}, "db": aegis}, indent=4))


def gcm(key, data):
    nonce = os.urandom(12)
    sealed = AESGCM(key).encrypt(nonce, data, None)
    return sealed[:-16], {"nonce": nonce.hex(), "tag": sealed[-16:].hex()}


master, salt = os.urandom(32), os.urandom(32)
body, params = gcm(master, json.dumps(aegis).encode())
slot, slot_params = gcm(Scrypt(salt=salt, length=32, n=1 << 15, r=8, p=1).derive(LOCK.encode()), master)
save("aegis-locked.json", json.dumps({"version": 1, "header": {"slots": [{"type": 2, "uuid": "y", "key": "00", "key_params": {}},
     {"type": 1, "uuid": "x", "key": slot.hex(), "key_params": slot_params, "n": 1 << 15, "r": 8, "p": 1, "salt": salt.hex(), "repaired": True}], "params": params}, "db": base64.b64encode(body).decode()}))
links = [f"otpauth://totp/{s}:{n}?secret={KEY}&issuer={s}&algorithm={a}&digits={d}&period={p}" for s, n, a, d, p in codes]
authenticator = {"version": 1, "entries": [{"id": "x", "content": {"uri": l, "entry_type": "Totp", "name": c[1]}, "note": None} for l, c in zip(links, codes)]}
save("proton-authenticator.json", json.dumps(authenticator))
salt, nonce = os.urandom(16), os.urandom(12)
sealed = nonce + AESGCM(hash_secret_raw(LOCK.encode(), salt, 2, 19 * 1024, 1, 32, Type.ID)).encrypt(nonce, json.dumps(authenticator).encode(), b"proton.authenticator.export.v1")
save("proton-authenticator-locked.json", json.dumps({"version": 1, "salt": base64.b64encode(salt).decode(), "content": base64.b64encode(sealed).decode()}))
raivo = json.dumps([{"issuer": s, "account": n, "secret": KEY, "algorithm": a, "digits": str(d), "kind": "TOTP", "timer": str(p), "pinned": "false", "counter": "0", "iconType": "", "iconValue": ""} for s, n, a, d, p in codes])
save("raivo.json", raivo)


def winzip(name, data):
    """A zip with one file in it, locked with AES-256 the way Raivo's are. Python can't write these itself."""
    salt = os.urandom(16)
    keys = hashlib.pbkdf2_hmac("sha1", LOCK.encode(), salt, 1000, 66)
    packed = zlib.compress(data)[2:-4]
    box = Cipher(algorithms.AES(keys[:32]), modes.ECB()).encryptor()
    stream = b"".join(box.update((n + 1).to_bytes(16, "little")) for n in range(len(packed) // 16 + 1))
    sealed = bytes(a ^ b for a, b in zip(packed, stream))
    body = salt + keys[64:] + sealed + hmac.new(keys[32:64], sealed, "sha1").digest()[:10]
    extra = struct.pack("<HHH2sBH", 0x9901, 7, 2, b"AE", 3, 8)
    middle = struct.pack("<HHHHHIIIHH", 51, 1, 99, 0, 0, 0, len(body), len(data), len(name), len(extra))
    local = b"PK\x03\x04" + middle + name + extra + body
    central = b"PK\x01\x02" + struct.pack("<H", 51) + middle + struct.pack("<HHHII", 0, 0, 0, 0, 0) + name + extra
    return local + central + b"PK\x05\x06" + struct.pack("<HHHHIIH", 0, 0, 1, 1, len(central), len(local), 0)


save("raivo-otp-export.zip", winzip(b"raivo-otp-export.json", raivo.encode()))
save("andotp.json", json.dumps([{"secret": KEY + "======", "issuer": s, "label": n, "digits": d, "type": "TOTP", "algorithm": a, "thumbnail": "Default", "period": p, "tags": []} for s, n, a, d, p in codes]))
java = [b - 256 if b > 127 else b for b in base64.b32decode(KEY)]
save("freeotp.json", json.dumps({"tokenOrder": [f"{s}:{n}" for s, n, *_ in codes], "tokens": [{"algo": a, "counter": 0, "digits": d, "issuerExt": s, "issuerInt": s, "label": n, "period": p, "secret": java, "type": "TOTP"} for s, n, a, d, p in codes]}))
save("lastpass-authenticator.json", json.dumps({"deviceId": "x", "version": 3, "accounts": [{"accountID": "x", "issuerName": s, "originalIssuerName": s, "userName": n, "originalUserName": n, "secret": KEY, "timeStep": p, "digits": d, "algorithm": a} for s, n, a, d, p in codes], "folders": []}))
save("links.txt", "\n".join(links) + "\n")
