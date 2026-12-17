import bz2,lzma,zlib,struct,numpy as np
MAGIC=b"AWMQ"
def zz(a): a=np.asarray(a,np.int64); return ((a<<1)^(a>>63)).astype(np.uint64)
def unzz(u): u=np.asarray(u,np.uint64).astype(np.int64); return (u>>1)^-(u&1)
def varint(a):
    out=bytearray()
    for x in a.tolist():
        while x>=128: out.append((x&127)|128); x>>=7
        out.append(x)
    return bytes(out)
def read_varints(b,i,n):
    out=[];
    for _ in range(n):
        x=s=0
        while True:
            c=b[i]; i+=1; x|=(c&127)<<s; s+=7
            if c<128: break
        out.append(x)
    return out,i
def load_awmh(raw):
    nv,nt=struct.unpack('<II',raw[8:16])
    V=np.frombuffer(raw,'<f4',nv*3,16).reshape(-1,3); T=np.frombuffer(raw,'<u4',nt*3,16+nv*12).reshape(-1,3).astype(np.int64)
    return V,T
def spread(x):
    x=(x|(x<<16))&0x30000FF; x=(x|(x<<8))&0x300F00F; x=(x|(x<<4))&0x30C30C3; x=(x|(x<<2))&0x9249249; return x
def encode(V,T):
    Q=np.round(V).astype(np.int64)
    u,inv=np.unique(Q,axis=0,return_inverse=True); T2=inv.ravel()[T]
    T2=T2[(T2[:,0]!=T2[:,1])&(T2[:,1]!=T2[:,2])&(T2[:,0]!=T2[:,2])]
    # quitar triángulos repetidos (mismo trío de vértices) conservando uno
    _,keep=np.unique(np.sort(T2,axis=1),axis=0,return_index=True); T2=T2[np.sort(keep)]
    c=u[T2].mean(1); c=((c-c.min(0))/(c.max(0)-c.min(0)+1)*1023).astype(np.uint64)
    m=spread(c[:,0])|(spread(c[:,1])<<1)|(spread(c[:,2])<<2)
    T2=T2[np.argsort(m,kind='stable')]
    o=[-1]*len(u); cnt=0; cs=[]
    for x in T2.ravel().tolist():
        if o[x]<0: o[x]=cnt; cs.append(0); cnt+=1
        else: cs.append(cnt-o[x])
    idx=np.array(o); used=idx>=0; newV=np.empty((cnt,3),np.int64); newV[idx[used]]=u[used]
    dv=np.diff(newV,axis=0,prepend=np.zeros((1,3),np.int64))
    body=struct.pack('<4sIII',MAGIC,1,cnt,len(T2))+b''.join(varint(zz(dv[:,k])) for k in range(3))+varint(np.array(cs,np.uint64))
    return body
def decode(body):
    assert body[:4]==MAGIC; _,nv,nt=struct.unpack('<III',body[4:16]); i=16; cols=[]
    for k in range(3):
        a,i=read_varints(body,i,nv); cols.append(np.cumsum(unzz(a)))
    V=np.stack(cols,1).astype(np.float32)
    cs,i=read_varints(body,i,nt*3); cnt=0; fl=[]
    for c in cs:
        if c==0: fl.append(cnt); cnt+=1
        else: fl.append(cnt-c)
    return V,np.array(fl,np.int64).reshape(-1,3)
