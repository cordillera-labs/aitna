#!/usr/bin/env python3
"""Experimental procedural skin binding -> standard animated GLB.

Reuses the anatomical research fixtures from pose_sweep_anatomy.py; does not
change Aitna grammar, typed IR, or the production GLB writer. Requires numpy.

The deformed geometry is a SINGLE REST MESH using fixed bone influences.
We compare LBS and dual quaternion skinning (DQS) at identical joint poses,
and prove GLB export via independently decoded accessor and animated matrices.
Corrective morphs are an optional experiment, not an anatomical solution.
"""
from __future__ import annotations

import argparse
import json
import math
import struct
import sys
import unittest
from pathlib import Path

import numpy as np

from pose_sweep_anatomy import anatomy, deform, fold_test, grid, pose_at, surface_area
from pose_sweep_spike import qmul, quat

ROOT = Path(__file__).resolve().parent


def unit_quat(q):
    a = np.array(q, dtype=float)
    return a / np.linalg.norm(a)


def q_conj(q):
    return np.array([q[0], -q[1], -q[2], -q[3]])


def q_multiply(a, b):
    return np.array(qmul(tuple(a), tuple(b)), dtype=float)


def q_vec(q, x):
    r = q_multiply(q_multiply(q, (0., *x)), q_conj(q))
    return r[1:]


def basis(q):
    return np.column_stack([q_vec(q, a) for a in np.eye(3)])


def mesh_for(scenario, rings=48, sectors=16):
    """Sample one fixed authored rest surface; continuous (s,theta) tags survive."""
    rest = deform(scenario, scenario.keyframes[0])
    pts, centers = grid(rest, rings, sectors)
    vertices = pts.reshape(-1, 3)
    indices = []
    for j in range(rings-1):
        for k in range(sectors):
            a, b = j*sectors+k, j*sectors+(k+1) % sectors
            c, d = (j+1)*sectors+k, (j+1)*sectors+(k+1) % sectors
            indices.extend((a, b, c, b, d, c))
    weights = []
    joints = []
    for i in range(rings):
        influences, _ = rest.weights(i/(rings-1))
        items = sorted(enumerate(influences), key=lambda x: -x[1])[:4]
        ids = [x[0] for x in items]
        ws = [x[1] for x in items]
        while len(ids) < 4:
            ids.append(0)
            ws.append(0)
        ws = np.asarray(ws, dtype=float)
        ws /= ws.sum()
        for _ in range(sectors):
            joints.append(ids)
            weights.append(ws.copy())
    return dict(rest=rest, vertices=vertices, indices=np.asarray(indices, dtype=np.uint32),
                joints=np.asarray(joints, dtype=np.uint16),
                weights=np.asarray(weights, dtype=np.float64),
                uvs=np.asarray([(i/(rings-1), j/sectors) for i in range(rings)
                                for j in range(sectors)],dtype=np.float32),
                rings=rings, sectors=sectors, centers=centers)


def skin_transform(bone):
    """Rest-to-pose matrix as (rotation, translation), with rest pivot fixed."""
    q = unit_quat(bone.rotation)
    R = basis(q)
    t = np.array(bone.posed) - R @ np.array(bone.pivot)
    return q, t


def lbs(mesh, bones, override_vertices=None):
    v = mesh['vertices'] if override_vertices is None else override_vertices
    out = np.zeros_like(v)
    for index, bone in enumerate(bones):
        q, t = skin_transform(bone)
        contribution = (v @ basis(q).T) + t
        w = (mesh['weights'] * (mesh['joints'] == index)).sum(axis=1)
        out += w[:,None] * contribution
    return out


def dqs(mesh, bones):
    """Pure rigid-transform dual quaternion blending, hemisphere aligned."""
    qs, ds = [], []
    for bone in bones:
        q, t = skin_transform(bone)
        qs.append(q)
        ds.append(.5*q_multiply([0., *t], q))
    qs, ds = np.asarray(qs), np.asarray(ds)
    out = np.zeros_like(mesh['vertices'])
    for j, (p, ids, weights) in enumerate(zip(mesh['vertices'],mesh['joints'],mesh['weights'])):
        main = qs[int(ids[np.argmax(weights)])]
        qr = np.zeros(4)
        qd = np.zeros(4)
        for index,w in zip(ids,weights):
            if w <= 0: continue
            sign = 1 if np.dot(qs[index],main)>=0 else -1
            qr += w*sign*qs[index]
            qd += w*sign*ds[index]
        size = np.linalg.norm(qr)
        if size < 1e-12: raise ValueError('Antipodal DQ cancellation')
        qr /= size
        qd /= size
        qd -= np.dot(qr,qd)*qr
        t = 2*q_multiply(qd,q_conj(qr))[1:]
        out[j] = q_vec(qr,p)+t
    return out


def metrics(mesh,posed, centers):
    surf = posed.reshape(mesh['rings'],mesh['sectors'],3)
    fold = fold_test(surf,centers)
    ref = mesh['vertices'].reshape(mesh['rings'],mesh['sectors'],3)
    # The rest volume proxy is not a robust enclosed-volume calculation.
    return {'inverted_fraction':round(fold['inverted_fraction'],6),
            'minimum_signed_area_jacobian':round(fold['minimum_signed_area_jacobian'],6),
            'surface_area_ratio':round(surface_area(surf)/surface_area(ref),6)}


def fit_corrective(mesh, bones, posed_target):
    """Fit ONE rest-space morph target for ONE pose via per-vertex LBS inverse.

    A non-invertible influence-blend matrix is a genuine failure case.
    This demo uses a path-sweep target to exercise the representation,
    not as endorsement of the target's anatomical quality.
    """
    l = lbs(mesh, bones)
    residual = posed_target - l
    B = np.zeros((len(mesh['vertices']),3,3),dtype=float)
    for index,bone in enumerate(bones):
        q,_=skin_transform(bone)
        w=(mesh['weights']*(mesh['joints']==index)).sum(axis=1)
        B += w[:,None,None]*basis(q)
    det = np.linalg.det(B)
    if np.any(np.abs(det)<1e-5):
        raise ValueError('Singular skinning map: cannot represent target as rest morph')
    delta = np.linalg.solve(B,residual[...,None])[...,0]
    fitted = lbs(mesh,bones,mesh['vertices']+delta)
    return delta, float(np.linalg.norm(fitted-posed_target,axis=1).max())


class GLBBuilder:
    def __init__(self):
        self.data = bytearray()
        self.views=[]
        self.accessors=[]

    def accessor(self, data, typ, component=5126, target=None, extrema=False):
        dtype={5126:np.float32,5123:np.uint16,5125:np.uint32}[component]
        arr=np.asarray(data,dtype=dtype)
        if arr.ndim==1: arr=arr.reshape(-1,1)
        assert arr.shape[1]=={'SCALAR':1,'VEC2':2,'VEC3':3,'VEC4':4,'MAT4':16}[typ]
        raw=arr.astype(dtype).tobytes(order='C')
        while len(self.data)%4:self.data.append(0)
        off=len(self.data); self.data.extend(raw)
        v={'buffer':0,'byteOffset':off,'byteLength':len(raw)}
        if target is not None:v['target']=target
        self.views.append(v)
        ac={'bufferView':len(self.views)-1,'componentType':component,
            'count':len(arr),'type':typ}
        if extrema:
            ac['min']=arr.min(axis=0).astype(float).tolist()
            ac['max']=arr.max(axis=0).astype(float).tolist()
        self.accessors.append(ac)
        return len(self.accessors)-1

    def write(self, json_doc, path):
        json_doc['buffers']=[{'byteLength':len(self.data)}]
        json_doc['bufferViews']=self.views
        json_doc['accessors']=self.accessors
        json_bytes=json.dumps(json_doc,separators=(',',':'),allow_nan=False).encode()
        json_bytes+=b' '*((-len(json_bytes))%4)
        binary=bytes(self.data)+b'\0'*((-len(self.data))%4)
        total=12+8+len(json_bytes)+8+len(binary)
        header=struct.pack('<4sII',b'glTF',2,total)
        path.write_bytes(header+struct.pack('<I4s',len(json_bytes),b'JSON')+json_bytes+
                         struct.pack('<I4s',len(binary),b'BIN\0')+binary)


def export_glb(scenario, path, with_corrective=False):
    """True animated glTF 2.0 skin; no custom extension needed for basic LBS."""
    mesh=mesh_for(scenario)
    n=len(mesh['rest'].bones)
    b=GLBBuilder()
    attr={'POSITION':b.accessor(mesh['vertices'],'VEC3',target=34962,extrema=True),
          'JOINTS_0':b.accessor(mesh['joints'],'VEC4',5123,target=34962),
          'WEIGHTS_0':b.accessor(mesh['weights'],'VEC4',target=34962),
          'TEXCOORD_0':b.accessor(mesh['uvs'],'VEC2',target=34962)}
    indices=b.accessor(mesh['indices'],'SCALAR',5125,target=34963)
    morph_delta=None
    if with_corrective:
        # Fit the exact animation pose at the morph-weight peak.
        # This is an export/representation test, NOT an acceptable target mesh.
        q=pose_at(scenario,0.5)
        pose=deform(scenario,q)
        target,_=grid(pose,mesh['rings'],mesh['sectors'])
        morph_delta,_=fit_corrective(mesh,pose.bones,target.reshape(-1,3))
    primitive={'attributes':attr,'indices':indices,'mode':4}
    if morph_delta is not None:
        primitive['targets']=[{'POSITION':b.accessor(morph_delta,'VEC3',target=34962)}]
    root={'asset':{'version':'2.0','generator':'Aitna procedural skin research spike (NOT production exporter)'},
          'scene':0,'scenes':[{'nodes':[0]}],
          'nodes':[{'name':'specimen','mesh':0,'skin':0}],
          'meshes':[{'primitives':[primitive]}],
          'skins':[], 'animations':[], 'extras':{'research':'NOT ratified Aitna language',
            'scenario':scenario.key,'notes':'GLB contains standard LBS; DQS comparison is outside glTF'}}
    if morph_delta is not None: root['meshes'][0]['weights']=[0.0]
    restp=[np.array(bone.pivot,dtype=float) for bone in mesh['rest'].bones]
    for i,p in enumerate(restp):
        local=p if i==0 else p-restp[i-1]
        node={'name':'deform_control_'+str(i),'translation':local.tolist(),
              'rotation':[0,0,0,1]}
        if i+1<n:node['children']=[i+2]
        root['nodes'].append(node)
    root['scenes'][0]['nodes'].append(1)
    ibm=[]
    for p in restp:
        m=np.eye(4)
        m[:3,3]=-p
        ibm.append(m.T.reshape(-1)) # glTF is column-major
    root['skins']=[{'joints':list(range(1,n+1)),'inverseBindMatrices':b.accessor(ibm,'MAT4')}]
    times=np.array([0.,.25,.5,.75,1.],dtype=np.float32)
    time_accessor=b.accessor(times,'SCALAR',extrema=True)
    channels=[]; samplers=[]
    for j in range(n):
        qs=[]
        for phase in times:
            angles=pose_at(scenario,float(phase))[j]
            ax,ay,az=[math.radians(v) for v in angles]
            q=unit_quat(qmul(qmul(quat((1,0,0),ax),quat((0,1,0),ay)),quat((0,0,1),az)))
            gltf=np.array([q[1],q[2],q[3],q[0]])
            if len(qs)>0 and np.dot(gltf,qs[-1])<0:gltf=-gltf
            qs.append(gltf)
        acc=b.accessor(qs,'VEC4')
        samplers.append({'input':time_accessor,'output':acc,'interpolation':'LINEAR'})
        channels.append({'sampler':len(samplers)-1,'target':{'node':j+1,'path':'rotation'}})
    if morph_delta is not None:
        # A one-peak demonstration weight curve; NOT an automatic pose driver.
        weights=np.array([0.,0.,1.,0.,0.],dtype=np.float32)
        acc=b.accessor(weights,'SCALAR')
        samplers.append({'input':time_accessor,'output':acc,'interpolation':'LINEAR'})
        channels.append({'sampler':len(samplers)-1,'target':{'node':0,'path':'weights'}})
    root['animations']=[{'name':'pose_test','samplers':samplers,'channels':channels}]
    b.write(root,path)
    return root


def parse_glb(path):
    data=path.read_bytes()
    magic,ver,length=struct.unpack_from('<4sII',data,0)
    assert magic==b'glTF' and ver==2 and length==len(data)
    jlen,jtype=struct.unpack_from('<I4s',data,12)
    assert jtype==b'JSON'
    document=json.loads(data[20:20+jlen])
    boff=20+jlen
    blen,btype=struct.unpack_from('<I4s',data,boff)
    assert btype==b'BIN\0'
    binary=data[boff+8:boff+8+blen]
    assert len(binary)>=document['buffers'][0]['byteLength']
    return document,binary


def decode_accessor(doc,buffer,idx):
    a=doc['accessors'][idx]
    v=doc['bufferViews'][a['bufferView']]
    dt={5126:np.float32,5123:np.uint16,5125:np.uint32}[a['componentType']]
    dims={'SCALAR':1,'VEC2':2,'VEC3':3,'VEC4':4,'MAT4':16}[a['type']]
    off=v.get('byteOffset',0)+a.get('byteOffset',0)
    return np.frombuffer(buffer,dtype=dt,count=a['count']*dims,offset=off).reshape(-1,dims).copy()


def roundtrip_pose(doc, binary, scenario, phase=0.5, morph=False):
    """Independent decode of the glTF-accessor LBS math at an animation key."""
    p=doc['meshes'][0]['primitives'][0]
    positions=decode_accessor(doc,binary,p['attributes']['POSITION'])
    ids=decode_accessor(doc,binary,p['attributes']['JOINTS_0'])
    weights=decode_accessor(doc,binary,p['attributes']['WEIGHTS_0'])
    skeleton=doc['skins'][0]
    ibms=decode_accessor(doc,binary,skeleton['inverseBindMatrices'])
    anim=doc['animations'][0]
    rotations={}
    for ch in anim['channels']:
        target=ch['target']
        if target['path']!='rotation':continue
        sam=anim['samplers'][ch['sampler']]
        t=decode_accessor(doc,binary,sam['input'])[:,0]
        j=np.flatnonzero(np.isclose(t,phase,atol=1e-6))
        if not len(j):raise AssertionError('Requested frame not an animation key')
        xyzw=decode_accessor(doc,binary,sam['output'])[int(j[0])]
        rotations[target['node']]=np.array([xyzw[3],xyzw[0],xyzw[1],xyzw[2]])
    globals_=[]
    for k,node_id in enumerate(skeleton['joints']):
        q=rotations[node_id]
        loc=np.array(doc['nodes'][node_id]['translation'])
        local=np.eye(4)
        local[:3,:3]=basis(q)
        local[:3,3]=loc
        globals_.append(local if k==0 else globals_[-1]@local)
    matrices=[m@ibm.reshape(4,4).T for m,ibm in zip(globals_,ibms)]
    if morph:
        delta=decode_accessor(doc,binary,p['targets'][0]['POSITION'])
        positions+=delta # corrective test is evaluated when weight is one at phase=.5
    out=np.zeros_like(positions,dtype=float)
    homog=np.column_stack([positions,np.ones(len(positions))])
    for i in range(len(positions)):
        for k in range(4):
            out[i] += weights[i,k]*(matrices[int(ids[i,k])]@homog[i])[:3]
    return out


def evaluate(rings=48,sectors=16):
    rows={}
    for scenario in anatomy():
        mesh=mesh_for(scenario,rings,sectors)
        samples={}
        for idx in (0,1,len(scenario.keyframes)-2):
            if idx in samples:continue
            q=scenario.keyframes[idx]
            d=deform(scenario,q)
            l=lbs(mesh,d.bones)
            dq=dqs(mesh,d.bones)
            _,centers=grid(d,rings,sectors)
            a=metrics(mesh,l,centers)
            b=metrics(mesh,dq,centers)
            samples[str(idx)]={'joint_degrees':q,'lbs':a,'dqs':b,
                               'max_lbs_dqs_delta':round(np.linalg.norm(l-dq,axis=1).max(),6)}
        rows[scenario.key]=samples
    return {'scope':'fixed rest-mesh weights and skinning, not tissue or artist-quality reference',
            'units':'illustrative anatomical fixtures, arbitrary model units',
            'inversion_warning':'signed radial Jacobian of open tube; not global intersection proof',
            'experiments':rows}


class SkinTests(unittest.TestCase):
    def test_weights_nonnegative_normalized_and_bounded(self):
        for s in anatomy():
            m=mesh_for(s,17,12)
            self.assertTrue(np.all(m['weights']>=0))
            self.assertTrue(np.allclose(m['weights'].sum(axis=1),1,atol=1e-6))
            self.assertLessEqual(m['joints'].max(),len(m['rest'].bones)-1)

    def test_lbs_matches_rest(self):
        for s in anatomy():
            m=mesh_for(s,17,12)
            out=lbs(m,deform(s,s.keyframes[0]).bones)
            self.assertLess(np.max(np.abs(out-m['vertices'])),1e-9)

    def test_dqs_matches_rest(self):
        for s in anatomy():
            m=mesh_for(s,17,12)
            out=dqs(m,deform(s,s.keyframes[0]).bones)
            self.assertLess(np.max(np.abs(out-m['vertices'])),1e-9)

    def test_dqs_endpoints_match_lbs_on_single_bone(self):
        s=anatomy()[0]
        m=mesh_for(s,17,12)
        d=deform(s,s.keyframes[2])
        l=lbs(m,d.bones)
        dq=dqs(m,d.bones)
        dominant=np.count_nonzero(m['weights']>1-1e-10,axis=1)>0
        self.assertLess(np.max(abs(l[dominant]-dq[dominant])),1e-8)

    def test_glb_animated_fk_roundtrips_to_lbs(self):
        from tempfile import TemporaryDirectory
        for s in anatomy():
            with self.subTest(s=s.key),TemporaryDirectory() as td:
                path=Path(td)/'specimen.glb'
                export_glb(s,path)
                doc,binary=parse_glb(path)
                self.assertEqual(doc['skins'][0]['joints'],list(range(1,len(s.transitions)+2)))
                mesh=mesh_for(s)
                out=roundtrip_pose(doc,binary,s,phase=0.5)
                expected=lbs(mesh,deform(s,pose_at(s,.5)).bones)
                self.assertLess(np.max(np.abs(out-expected)),1.5e-5)

    def test_corrective_morph_target_roundtrip_matches_requested_pose(self):
        from tempfile import TemporaryDirectory
        s=anatomy()[0]
        # The animation morph reaches weight 1 at phase 0.5; the correction
        # must be fitted against that exact animated pose.
        with TemporaryDirectory() as td:
            path=Path(td)/'corrective.glb'
            export_glb(s,path,with_corrective=True)
            doc,raw=parse_glb(path)
            self.assertIn('targets',doc['meshes'][0]['primitives'][0])
            self.assertTrue(any(c['target']['path']=='weights' for c in doc['animations'][0]['channels']))
            # Decode delta and test the SAME fitting pose independently.
            attr=doc['meshes'][0]['primitives'][0]
            delta=decode_accessor(doc,raw,attr['targets'][0]['POSITION'])
            m=mesh_for(s)
            q=pose_at(s,0.5)
            d=deform(s,q)
            target,_=grid(d,m['rings'],m['sectors'])
            fitted=roundtrip_pose(doc,raw,s,phase=0.5,morph=True)
            self.assertLess(np.max(abs(fitted-target.reshape(-1,3))),2e-5)

if __name__=='__main__':
    parser=argparse.ArgumentParser()
    parser.add_argument('--test',action='store_true')
    parser.add_argument('--output',type=Path,default=Path('build/skin_spike'))
    args=parser.parse_args()
    if args.test:
        unittest.main(argv=[sys.argv[0]],verbosity=2)
    else:
        args.output.mkdir(parents=True,exist_ok=True)
        (args.output/'metrics.json').write_text(json.dumps(evaluate(),indent=2)+'\n')
        for s in anatomy():
            export_glb(s,args.output/(s.key+'.glb'))
        export_glb(anatomy()[0],args.output/'human_arm_corrective.glb',with_corrective=True)
        print(f'Wrote 7 animated GLB files and metrics to {args.output}')
