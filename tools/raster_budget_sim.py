import glob,subprocess,os,json,sys
from concurrent.futures import ThreadPoolExecutor as T
S=os.environ.get('AITNA_STUDY_TMP','/tmp/'); R=os.path.dirname(os.path.dirname(os.path.abspath(__file__)))+'/'
if not os.path.exists(S+'rows.json'):
    fs=[f for d in ('gallery','eval/programs','assets/lib') for f in sorted(glob.glob(R+f'aitna/{d}/*.aitna'))]
    def go(f):
        r=subprocess.run([R+'rust/target/release/aitna','export','glb',f,'-o',S+f'rw_{os.path.basename(f)}{len(f)}.glb','--allow-partial','--force'],capture_output=True,text=True,env={**os.environ,'AITNA_LOSS':'1','AITNA_LOSS_MAX':'1e9'})
        try: os.remove(S+f'rw_{os.path.basename(f)}{len(f)}.glb')
        except OSError: pass
        return f,[l[4:].split('|') for l in r.stderr.splitlines() if l.startswith('ROW')]
    json.dump(dict(T(4).map(go,fs)),open(S+'rows.json','w'))
D=json.load(open(S+'rows.json'))
def tex(ch): c=set(ch.split(',')); return len({'mr' if x in('roughness','metallic') else x for x in c})
MB=lambda z,n: n*(1024*z)**2*16/3e6
def policy(tau,budget,gain):
    tot=0; worst=[]; big=0; low=0; bad=0; n=0
    for f,rows in D.items():
        sl=[[tex(r[1]),[float(x) for x in r[2:5]],0] for r in rows]; n+=len(sl)
        spent=sum(MB(1,s[0]) for s in sl)
        while True:
            c=[]
            for s in sl:
                if s[2]<2 and s[1][s[2]]>tau and s[1][s[2]]-s[1][s[2]+1]>gain:
                    c.append(((s[1][s[2]]-s[1][s[2]+1])/(MB(2**(s[2]+1),s[0])-MB(2**s[2],s[0])),s))
            c=[x for x in c if spent+MB(2**(x[1][2]+1),x[1][0])-MB(2**x[1][2],x[1][0])<=budget] or []
            if not c: break
            s=max(c,key=lambda x:x[0])[1]; spent+=MB(2**(s[2]+1),s[0])-MB(2**s[2],s[0]); s[2]+=1
        tot+=spent; big=max(big,spent); L=[s[1][s[2]] for s in sl]; worst+=L; low+=sum(s[2]>0 for s in sl)
    worst.sort(); return tot,big,low,n,sum(x*x for x in worst)**.5/len(worst)**.5,sum(x>10 for x in worst),sum(x>5 for x in worst)
print('slots with a 1024 raster',sum(len(v) for v in D.values()),'models',sum(bool(v) for v in D.values()))
for a in ((1e9,1e9,0),(3,1e9,0),(5,1e9,0),(5,128,0),(5,96,0),(5,64,0),(3,128,0),(3,128,1.5),(3,96,1.5),(3,64,1.5)): 
    p=policy(*a); print('tau %-6g budget %-6g gain>%g : GPU %5.0f MB, largest model %4.0f, grown %d/%d, rms loss %.1f, slots >10: %d, >5: %d'%(a+p))
