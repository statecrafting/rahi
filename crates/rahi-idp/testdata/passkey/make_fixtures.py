import os, json, base64, hashlib, sys
out = sys.argv[1]
def b64u(b): return base64.urlsafe_b64encode(b).rstrip(b'=').decode()
def head(major, n):
    if n < 24: return bytes([major<<5 | n])
    if n < 256: return bytes([major<<5 | 24, n])
    if n < 65536: return bytes([major<<5 | 25]) + n.to_bytes(2,'big')
    return bytes([major<<5 | 26]) + n.to_bytes(4,'big')
def uint(n): return head(0,n)
def int_(n): return uint(n) if n >= 0 else head(1, -1-n)
def bstr(b): return head(2,len(b)) + b
def tstr(s): b=s.encode(); return head(3,len(b)) + b
def cmap(pairs): return head(5,len(pairs)) + b''.join(k+v for k,v in pairs)
def carr(items): return head(4,len(items)) + b''.join(items)
rnd = lambda n, seed: hashlib.sha256(seed.encode()).digest()[:n] if n<=32 else (hashlib.sha256(seed.encode()).digest()+hashlib.sha256((seed+'2').encode()).digest())[:n]
RP = hashlib.sha256(b'cell.example.com').digest()
def auth_data(cred_id, cose, flags=0x45):
    return RP + bytes([flags]) + (7).to_bytes(4,'big') + rnd(16,'aaguid') + len(cred_id).to_bytes(2,'big') + cred_id + cose
def es256(seed):
    return cmap([(int_(1),int_(2)),(int_(3),int_(-7)),(int_(-1),int_(1)),(int_(-2),bstr(rnd(32,seed+'x'))),(int_(-3),bstr(rnd(32,seed+'y')))])
def eddsa(seed):
    return cmap([(int_(1),int_(1)),(int_(3),int_(-8)),(int_(-1),int_(6)),(int_(-2),bstr(rnd(32,seed+'x')))])
def rs1(seed):
    return cmap([(int_(1),int_(3)),(int_(3),int_(-65535)),(int_(-1),bstr(rnd(64,seed+'n'))),(int_(-2),bstr(b'\x01\x00\x01'))])
def none_obj(ad): return cmap([(tstr('fmt'),tstr('none')),(tstr('attStmt'),cmap([])),(tstr('authData'),bstr(ad))])
def packed_obj(ad, alg): return cmap([(tstr('fmt'),tstr('packed')),(tstr('attStmt'),cmap([(tstr('alg'),int_(alg)),(tstr('sig'),bstr(rnd(64,'sig'))),(tstr('x5c'),carr([bstr(rnd(48,'cert'))]))])),(tstr('authData'),bstr(ad))])
def body(name, raw_id, obj):
    return {"passkey_name": name, "data": {"id": b64u(raw_id), "rawId": b64u(raw_id), "type": "public-key", "extensions": {},
            "response": {"attestationObject": b64u(obj), "clientDataJSON": b64u(b'{"type":"webauthn.create"}')}}}
expected = {}
def emit(fname, b, exp=None):
    json.dump(b, open(os.path.join(out, fname), 'w'), indent=2); open(os.path.join(out,fname),'a').write('\n')
    if exp: expected[fname] = exp
cid = rnd(32,'es256-id'); k = es256('es'); emit('es256.json', body('laptop', cid, none_obj(auth_data(cid,k))), {"credential_id": b64u(cid), "cose_key": b64u(k), "alg": -7})
cid2 = rnd(16,'eddsa-id'); k2 = eddsa('ed'); emit('eddsa_packed.json', body('yubikey', cid2, packed_obj(auth_data(cid2,k2), -8)), {"credential_id": b64u(cid2), "cose_key": b64u(k2), "alg": -8})
cid3 = rnd(20,'rs1-id'); emit('unsupported_alg.json', body('old', cid3, none_obj(auth_data(cid3, rs1('rs')))))
obj = none_obj(auth_data(cid, k)); emit('malformed.json', body('cut', cid, obj[:len(obj)-20]))
emit('mismatched_raw_id.json', body('other', rnd(32,'not-it'), none_obj(auth_data(cid, k))))
json.dump(expected, open(os.path.join(out,'expected.json'),'w'), indent=2); open(os.path.join(out,'expected.json'),'a').write('\n')
