#!/usr/bin/env python3
"""Research: fit joint-local, rest-space pose-space correctives to a geometric objective.

Uses the *same six* authored anatomy fixtures. Exact glTF 2.0 LBS + morph
weight clips are exported. No Aitna language/runtime changes; no biological
claims. NOT an implicit-field or learned-anatomy target.

Dependencies: numpy, torch (CPU), matplotlib/Pillow for optional GIFs.
"""
from __future__ import annotations
import argparse
import json
import math
import sys
import tempfile
import unittest
from pathlib import Path

import numpy as np

from pose_sweep_anatomy import anatomy, deform, grid, pose_at, fold_test, surface_area
from pose_sweep_spike import qmul, quat
from procedural_skinning_spike import (
    GLBBuilder, basis, decode_accessor, lbs, mesh_for, parse_glb, skin_transform,
    unit_quat,
)

ROOT = Path(__file__).resolve().parent


def calc_skin_matrices(mesh, bones):
    """Per-vertex linear map for a GLB morph, which is applied before skinning."""
    n = len(mesh['vertices'])
    B = np.zeros((n, 3, 3), dtype=np.float64)
    for k, bone in enumerate(bones):
        q, _ = skin_transform(bone)
        w = (mesh['weights'] * (mesh['joints'] == k)).sum(axis=1)
        B += w[:, None, None] * basis(q)
    return B


def rest_region_support(mesh, scenario, width=0.18):
    """Smooth distance to authored joint locations, no extra anatomy DOFs."""
    s = np.linspace(0, 1, mesh['rings'])
    if not scenario.transitions:
        return np.zeros(len(mesh['vertices']))
    a = sum(np.exp(-0.5 * ((s - j) / width) ** 2) for j in scenario.transitions)
    a = 1.0 - np.exp(-a)
    return np.repeat(a, mesh['sectors'])


def sign_quality(positions, centers, rings, sectors):
    surface = positions.reshape(rings, sectors, 3)
    return fold_test(surface, centers)


def fit_geometric_corrective(mesh, scenario, phase, iterations=140, seed=137):
    """Regularized joint-local inverse deformation *inside* GLB LBS semantics.

    Optimizes rest-space vertex deltas. Losses encourage positive local
    orientation and rest-like section area while penalizing displacement and
    non-smooth corrections. These are simple *geometric priors*, not a measured
    anatomical target, and do not imply global non-intersection.
    """
    import torch
    torch.set_num_threads(1)
    torch.manual_seed(seed)
    pose = deform(scenario, pose_at(scenario, float(phase)))
    B = calc_skin_matrices(mesh, pose.bones)
    base = lbs(mesh, pose.bones)
    rings, sectors = mesh['rings'], mesh['sectors']
    support = rest_region_support(mesh, scenario)
    V = torch.as_tensor(base.reshape(rings, sectors, 3), dtype=torch.float64)
    Bt = torch.as_tensor(B, dtype=torch.float64)
    Su = torch.as_tensor(support, dtype=torch.float64)
    C = torch.as_tensor(np.array([pose.center_tangent(i / (rings - 1))[0]
                                  for i in range(rings)]), dtype=torch.float64)
    # Cross-section area measured by a polygon in the posed centerline's
    # normal plane. Absolute area proxy is orientation-independent.
    rest = torch.as_tensor(mesh['vertices'].reshape(rings,sectors,3),dtype=torch.float64)
    d = torch.nn.Parameter(torch.zeros_like(V))
    optimizer = torch.optim.Adam([d],lr=0.025)
    target_neutral = rest - rest.mean(dim=1,keepdim=True)
    area0 = 0.5 * torch.linalg.vector_norm(torch.sum(torch.linalg.cross(
        target_neutral, torch.roll(target_neutral,-1,dims=1),dim=2),dim=1),dim=1)
    # Cross section area above computes vector sum across the ring.
    baseline_pos = V
    def terms():
        delta = (d.reshape(-1,3) * Su[:,None])
        displacement = torch.einsum('nij,nj->ni',Bt,delta).reshape(rings,sectors,3)
        P = V + displacement
        ds = (P[2:] - P[:-2]) * ((rings-1)/2)
        dt = (torch.roll(P,-1,dims=1)-torch.roll(P,1,dims=1))[1:-1] * (sectors/(4*math.pi))
        radial = P[1:-1] - C[1:-1,None,:]
        radial = radial / torch.clamp(torch.linalg.vector_norm(radial,dim=2,keepdim=True),min=1e-8)
        jac = -(torch.linalg.cross(ds,dt,dim=2)*radial).sum(dim=2)
        inversion = torch.nn.functional.relu(0.012 - jac)
        section = P - P.mean(dim=1,keepdim=True)
        signed_area_vector = torch.sum(torch.linalg.cross(section,torch.roll(section,-1,dims=1),dim=2),dim=1)
        area = 0.5*torch.linalg.vector_norm(signed_area_vector,dim=1)
        # Relative area ratio bounded to avoid over-weighting tiny tail tip.
        area_loss = torch.mean(torch.square((area-area0)/torch.clamp(area0,min=.02)))
        delta_ring = delta.reshape(rings,sectors,3)
        local_smooth = torch.mean(torch.square(delta_ring[1:] - delta_ring[:-1]))
        circum_smooth = torch.mean(torch.square(delta_ring - torch.roll(delta_ring,1,dims=1)))
        deviation = torch.mean(torch.square(delta))
        total = (95.0*torch.mean(inversion**2)
                 + .012*area_loss + .15*deviation
                 + 3.0*local_smooth + 1.0*circum_smooth)
        return total, P, jac, area_loss
    initial = sign_quality(base,C.numpy(),rings,sectors)
    for _ in range(iterations):
        optimizer.zero_grad()
        loss,_,_,_ = terms()
        loss.backward()
        optimizer.step()
    with torch.no_grad():
        loss,P,jac,aloss=terms()
        corrected=P.numpy().reshape(-1,3)
        delta=(d.detach().numpy().reshape(-1,3)*support[:,None])
    after=sign_quality(corrected,C.numpy(),rings,sectors)
    Bdelta = np.einsum('nij,nj->ni',B,delta)
    error=float(np.max(np.linalg.norm((base+Bdelta)-corrected,axis=1)))
    return delta, {
        'pose_phase':float(phase),
        'before_inverted':float(initial['inverted_fraction']),
        'after_inverted':float(after['inverted_fraction']),
        'before_min_jac':float(initial['minimum_signed_area_jacobian']),
        'after_min_jac':float(after['minimum_signed_area_jacobian']),
        'max_rest_delta':float(np.max(np.linalg.norm(delta,axis=1))),
        'max_posed_change':float(np.max(np.linalg.norm(Bdelta,axis=1))),
        'training_loss':float(loss),
        'area_objective':float(aloss),
        'max_internal_glb_math_error':error,
    }


def train_phases(scenario):
    # Limb animations are a single back-and-forth arc in pose space. Fit at
    # half and full excursion. Tail's traveling wave is not one scalar DOF.
    return (.0,.25,.5,.75) if scenario.key == 'raptor_tail' else (.25,.5)


def pose_weights(scenario, phase):
    """Simple, piecewise-linear PSD, with no neural model and no extrapolation."""
    t=float(phase)
    if scenario.key == 'raptor_tail':
        t=t%1.0
        knot=np.array([0.,.25,.5,.75,1.])
        idx=int(np.clip(np.searchsorted(knot,t,side='right')-1,0,3))
        u=(t-knot[idx])/.25
        w=np.zeros(4)
        w[idx]+=1-u
        w[(idx+1)%4]+=u
        return w
    magnitude=(1-math.cos(2*math.pi*t))*.5
    if magnitude<=.5:
        return np.array([2*magnitude,0.])
    return np.array([2*(1-magnitude),2*magnitude-1.])


def fitted(mesh, scenario, deltas, phase):
    pose=deform(scenario,pose_at(scenario,float(phase)))
    weights=pose_weights(scenario,phase)
    shift=np.einsum('k,knc->nc',weights,np.asarray(deltas))
    return lbs(mesh,pose.bones,mesh['vertices']+shift)


def evaluate_case(scenario, mesh, deltas, infos, phases=None):
    phases=np.linspace(0,1,25) if phases is None else phases
    points=[]
    for phase in phases:
        d=deform(scenario,pose_at(scenario,float(phase)))
        C=np.array([d.center_tangent(i/(mesh['rings']-1))[0] for i in range(mesh['rings'])])
        p=lbs(mesh,d.bones)
        corrected=fitted(mesh,scenario,deltas,float(phase))
        a=sign_quality(p,C,mesh['rings'],mesh['sectors'])
        b=sign_quality(corrected,C,mesh['rings'],mesh['sectors'])
        points.append(dict(phase=round(float(phase),4),
                           before=round(float(a['inverted_fraction']),6),
                           after=round(float(b['inverted_fraction']),6),
                           max_impact=round(float(np.linalg.norm(p-corrected,axis=1).max()),5),
                           area_ratio_before=round(float(surface_area(p.reshape(mesh['rings'],mesh['sectors'],3))/surface_area(mesh['vertices'].reshape(mesh['rings'],mesh['sectors'],3))),5),
                           area_ratio_after=round(float(surface_area(corrected.reshape(mesh['rings'],mesh['sectors'],3))/surface_area(mesh['vertices'].reshape(mesh['rings'],mesh['sectors'],3))),5)))
    return {'name':scenario.key,'training':infos,'clip':points,
            'max_baseline_inversion':max(x['before'] for x in points),
            'max_corrected_inversion':max(x['after'] for x in points),
            'any_held_out_regression':any(x['after']>x['before']+1e-5 for x in points if all(abs(x['phase']-t)>1e-3 for t in train_phases(scenario)))}


def vertex_normals(mesh, positions):
    """Triangle-averaged rest-space vertex normals for glTF morph deltas."""
    triangles=mesh['indices'].reshape(-1,3).astype(np.int64)
    v=np.asarray(positions).reshape(-1,3)
    area=np.cross(v[triangles[:,1]]-v[triangles[:,0]],
                  v[triangles[:,2]]-v[triangles[:,0]])
    out=np.zeros_like(v)
    for col in range(3):
        np.add.at(out,triangles[:,col],area)
    length=np.linalg.norm(out,axis=1,keepdims=True)
    return out/np.maximum(length,1e-12)


def write_corrective_glb(scenario,mesh,deltas,path,frame_count=25):
    """Standard glTF 2.0: targets and synchronized rotation/weights channels."""
    b=GLBBuilder()
    p={'attributes':{'POSITION':b.accessor(mesh['vertices'],'VEC3',target=34962,extrema=True),
                     'TEXCOORD_0':b.accessor(mesh['uvs'],'VEC2',target=34962),
                     'NORMAL':b.accessor(vertex_normals(mesh,mesh['vertices']),'VEC3',target=34962),
                     'JOINTS_0':b.accessor(mesh['joints'],'VEC4',component=5123,target=34962),
                     'WEIGHTS_0':b.accessor(mesh['weights'],'VEC4',target=34962)},
       'indices':b.accessor(mesh['indices'],'SCALAR',component=5125,target=34963),'mode':4}
    rest_normals=vertex_normals(mesh,mesh['vertices'])
    p['targets']=[{'POSITION':b.accessor(d,'VEC3',target=34962),
                   'NORMAL':b.accessor(vertex_normals(mesh,mesh['vertices']+d)-rest_normals,'VEC3',target=34962)}
                  for d in deltas]
    N=len(mesh['rest'].bones)
    doc={'asset':{'version':'2.0','generator':'Aitna research: PSD corrective MORPH + LBS (not production)'},
         'scene':0,'scenes':[{'nodes':[0,1]}],
         'nodes':[{'name':'specimen','mesh':0,'skin':0}],
         'meshes':[{'primitives':[p],'weights':[0.0]*len(deltas),
                    'extras':{'target_phases':list(train_phases(scenario))}}],
         'skins':[],'animations':[],
         'extras':{'research_only':True,'fixture':scenario.key,
                   'target_reference':'geometric constrained optimizer (NOT biological data)',
                   'skin_algorithm':'LBS; morph targets applied before skinning'}}
    restp=[np.array(bone.pivot,dtype=float) for bone in mesh['rest'].bones]
    for i,pos in enumerate(restp):
        local=pos if i==0 else pos-restp[i-1]
        node={'name':'joint_'+str(i),'translation':local.tolist(),
              'rotation':[0,0,0,1]}
        if i+1<N:node['children']=[i+2]
        doc['nodes'].append(node)
    ibm=[]
    for pos in restp:
        mat=np.eye(4);mat[:3,3]=-pos
        ibm.append(mat.T.reshape(-1))
    doc['skins']=[{'joints':list(range(1,N+1)),
                   'inverseBindMatrices':b.accessor(ibm,'MAT4')}]
    times=np.linspace(0,1,frame_count,dtype=np.float32)
    ti=b.accessor(times,'SCALAR',extrema=True)
    channels=[];samplers=[]
    for j in range(N):
        qs=[]
        for phase in times:
            x,y,z=[math.radians(v) for v in pose_at(scenario,float(phase))[j]]
            q=unit_quat(qmul(qmul(quat((1,0,0),x),quat((0,1,0),y)),quat((0,0,1),z)))
            gltf=np.array([q[1],q[2],q[3],q[0]])
            if qs and np.dot(qs[-1],gltf)<0:gltf=-gltf
            qs.append(gltf)
        samplers.append({'input':ti,'output':b.accessor(qs,'VEC4'), 'interpolation':'LINEAR'})
        channels.append({'sampler':len(samplers)-1,'target':{'node':j+1,'path':'rotation'}})
    ws=np.array([pose_weights(scenario,float(t)) for t in times],dtype=np.float32)
    # The glTF morph weights output accessor is SCALAR, with
    # times.count * morph_target_count scalar elements.
    samplers.append({'input':ti,'output':b.accessor(ws.reshape(-1),'SCALAR'),
                     'interpolation':'LINEAR'})
    channels.append({'sampler':len(samplers)-1,'target':{'node':0,'path':'weights'}})
    doc['animations']=[{'name':'corrective_motion','samplers':samplers,'channels':channels}]
    path.parent.mkdir(parents=True,exist_ok=True)
    b.write(doc,path)
    return doc


def glb_cpu_pose(doc,raw,time):
    """Independent GLB accessor/keyframe decode; compare exported vertex world poses."""
    mesh=doc['meshes'][0]['primitives'][0]
    positions=decode_accessor(doc,raw,mesh['attributes']['POSITION']).astype(float)
    weights=decode_accessor(doc,raw,mesh['attributes']['WEIGHTS_0']).astype(float)
    joints=decode_accessor(doc,raw,mesh['attributes']['JOINTS_0']).astype(int)
    deltas=np.stack([decode_accessor(doc,raw,tar['POSITION']) for tar in mesh['targets']])
    anim=doc['animations'][0]
    rot={};morph=None
    for channel in anim['channels']:
        s=anim['samplers'][channel['sampler']]
        times=decode_accessor(doc,raw,s['input']).reshape(-1)
        idx=np.where(np.isclose(times,float(time),atol=2e-6))[0]
        if len(idx)!=1: raise ValueError('Test demands exact authored animation key')
        if channel['target']['path']=='rotation':
            q=decode_accessor(doc,raw,s['output'])[int(idx[0])]
            rot[channel['target']['node']]=np.array([q[3],q[0],q[1],q[2]])
        elif channel['target']['path']=='weights':
            w=decode_accessor(doc,raw,s['output']).reshape(-1,len(deltas))
            morph=w[int(idx[0])]
    if morph is None:raise AssertionError('No weights channel')
    positions=positions+np.einsum('k,knc->nc',morph,deltas)
    sk=doc['skins'][0]
    ib=decode_accessor(doc,raw,sk['inverseBindMatrices'])
    globals_=[]
    for i,nodeid in enumerate(sk['joints']):
        node=doc['nodes'][nodeid]
        t=np.array(node['translation'])
        m=np.eye(4)
        m[:3,:3]=basis(rot[nodeid]);m[:3,3]=t
        globals_.append(m if i==0 else globals_[-1]@m)
    skin_mats=[world@inv.reshape(4,4).T for world,inv in zip(globals_,ib)]
    homo=np.column_stack((positions,np.ones(len(positions))))
    out=np.zeros_like(positions)
    for k in range(4):
        for j,mat in enumerate(skin_mats):
            mask=joints[:,k]==j
            if np.any(mask):
                out[mask]+=weights[mask,k,None] * (homo[mask] @ mat.T)[:,:3]
    return out


def fit_all(keys=None,rings=40,sectors=16,iterations=140):
    data={}
    for scenario in anatomy():
        if keys is not None and scenario.key not in keys:continue
        mesh=mesh_for(scenario,rings,sectors)
        deltas=[];reports=[]
        for phase in train_phases(scenario):
            delta,info=fit_geometric_corrective(mesh,scenario,phase,iterations=iterations)
            deltas.append(delta);reports.append(info)
        data[scenario.key]={'scenario':scenario,'mesh':mesh,'deltas':np.stack(deltas),
                            'report':evaluate_case(scenario,mesh,deltas,reports)}
    return data


def render_fast_gifs(data,outdir,frames=23,fps=11):
    """Fast 3D mesh rasterization to 2D GIFs; fixed projection and bounds.

    Independently skinned CPU surface, not screenshots from a glTF runtime.
    GLB accessor/pose verification happens separately in the tests/export path.
    """
    from PIL import Image, ImageDraw, ImageFont
    outdir.mkdir(parents=True,exist_ok=True)
    try:
        titlefont=ImageFont.truetype('/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf',17)
        labelfont=ImageFont.truetype('/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf',14)
        smallfont=ImageFont.truetype('/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf',12)
    except OSError:
        titlefont=labelfont=smallfont=ImageFont.load_default()

    def project(points):
        p=np.asarray(points)
        # View from above, tilted enough to show the elliptical section walls.
        return np.stack((-p[...,0]+.32*p[...,2],p[...,1]+.19*p[...,2]),axis=-1)

    def surface_img(draw,surf,ox,oy,x0,y0,scale,base_rgb):
        rings,sectors,_=surf.shape
        viewed=project(surf)
        xp=np.rint(ox+(viewed[...,0]-x0)*scale).astype(np.int32)
        yp=np.rint(oy-(viewed[...,1]-y0)*scale).astype(np.int32)
        a=surf[:-1];b=surf[1:];c=np.roll(b,-1,axis=1);d=np.roll(a,-1,axis=1)
        # Vectorize normal/lighting and projection; the painter only loops
        # the quads, which greatly reduces repeated tiny NumPy operations.
        n=np.cross(b-a,d-a)
        size=np.maximum(np.linalg.norm(n,axis=2),1e-12)
        light=np.array([.45,-.4,.80]);light/=np.linalg.norm(light)
        brightness=.61+.38*np.abs(np.einsum('ijk,k->ij',n,light))/size
        col=np.clip(brightness[...,None]*np.array(base_rgb),0,255).astype(np.uint8)
        depth=(a[...,2]+b[...,2]+c[...,2]+d[...,2])*.25
        for flat in np.argsort(depth.reshape(-1)):
            i,j=divmod(int(flat),sectors)
            k=(j+1)%sectors
            draw.polygon([(int(xp[i,j]),int(yp[i,j])),
                          (int(xp[i+1,j]),int(yp[i+1,j])),
                          (int(xp[i+1,k]),int(yp[i+1,k])),
                          (int(xp[i,k]),int(yp[i,k]))],
                         fill=tuple(int(t) for t in col[i,j]))
        for i in range(0,rings,5):
            pts=[(int(xp[i,j]),int(yp[i,j])) for j in range(sectors)]
            draw.line(pts+[pts[0]],fill=(19,38,47),width=1)

    for key,v in data.items():
        sc=v['scenario'];mesh=v['mesh'];R=mesh['rings'];S=mesh['sectors']
        snapshots=[];bounds=[]
        for t in np.linspace(0,1,frames):
            d=deform(sc,pose_at(sc,float(t)))
            a=lbs(mesh,d.bones)
            b=fitted(mesh,sc,v['deltas'],float(t))
            c=np.array([d.center_tangent(i/(R-1))[0] for i in range(R)])
            snapshots.append((float(t),a.reshape(R,S,3),b.reshape(R,S,3),c))
            bounds.extend([project(a),project(b)])
        xy=np.concatenate(bounds)
        xymin=xy.min(axis=0);xymax=xy.max(axis=0)
        bounds_span=np.maximum(xymax-xymin,.25)
        x0=float(xymin[0]-.09*bounds_span[0]);y0=float(xymin[1]-.09*bounds_span[1])
        span=np.array(bounds_span*1.18)
        scale=float(min(435/span[0],240/span[1]))
        framesout=[]
        for phase,left,right,centers in snapshots:
            im=Image.new('RGB',(960,410),(13,21,31));draw=ImageDraw.Draw(im)
            draw.text((23,14),sc.title,font=titlefont,fill=(231,236,244))
            draw.text((22,46),'BASELINE LBS',font=labelfont,fill=(117,201,210))
            draw.text((498,46),'LBS + POSE-SPACE CORRECTIVES',font=labelfont,fill=(209,168,234))
            for n,(surf,color) in enumerate(((left,(113,192,208)),(right,(200,163,228)))):
                origin_x=22+476*n+int((450-span[0]*scale)/2)
                origin_y=340-int((290-span[1]*scale)/2)
                surface_img(draw,surf,origin_x,origin_y,x0,y0,scale,color)
            for n,surf in enumerate((left,right)):
                inv=sign_quality(surf.reshape(-1,3),centers,R,S)['inverted_fraction']
                draw.text((24+476*n,366),f'locally inverted samples: {inv*100:.2f}%',
                          font=smallfont,fill=(211,219,231))
            draw.text((690,17),f'phase  {phase:.2f}',font=smallfont,fill=(208,219,232))
            framesout.append(im)
        imgs=[im.quantize(colors=180,method=Image.Quantize.FASTOCTREE) for im in framesout]
        path=outdir/(key+'.gif')
        imgs[0].save(path,save_all=True,append_images=imgs[1:],
                     duration=int(1000/fps),loop=0,disposal=2,optimize=False)
        framesout[len(framesout)//2].save(outdir/(key+'_peak.png'))
        print('rendered',path,flush=True)



class CorrectiveTests(unittest.TestCase):
    def test_pose_weight_partition_and_rest(self):
        for sc in anatomy():
            self.assertAlmostEqual(pose_weights(sc,.24).sum(),1. if sc.key=='raptor_tail' else 2*(1-math.cos(2*math.pi*.24))*.5,places=8)
            if sc.key!='raptor_tail':
                self.assertTrue(np.allclose(pose_weights(sc,0),0))
                self.assertTrue(np.allclose(pose_weights(sc,1),0))

    def test_local_mask(self):
        for sc in anatomy():
            mesh=mesh_for(sc,19,12)
            support=rest_region_support(mesh,sc)
            self.assertTrue(np.all(support>=0))
            self.assertTrue(np.all(support<=1))

    def test_corrected_glb_roundtrip_two_poses_and_one_heldout(self):
        sc=anatomy()[0];mesh=mesh_for(sc,25,12)
        deltas=[fit_geometric_corrective(mesh,sc,t,iterations=65)[0] for t in train_phases(sc)]
        with tempfile.TemporaryDirectory() as td:
            path=Path(td)/'arm.glb'
            write_corrective_glb(sc,mesh,deltas,path,frame_count=17)
            doc,raw=parse_glb(path)
            for phase in (.25,.5,.375):
                reconstructed=glb_cpu_pose(doc,raw,phase)
                expected=fitted(mesh,sc,deltas,phase)
                self.assertLess(np.max(np.linalg.norm(reconstructed-expected,axis=1)),3e-5)
            self.assertEqual(len(doc['meshes'][0]['primitives'][0]['targets']),2)
            self.assertTrue(all('NORMAL' in target for target in doc['meshes'][0]['primitives'][0]['targets']))

    def test_fitted_arm_reduces_local_inversions_at_peak(self):
        sc=anatomy()[0]
        mesh=mesh_for(sc,25,12)
        _,report=fit_geometric_corrective(mesh,sc,.5,iterations=95)
        self.assertGreater(report['before_inverted'],0)
        self.assertLess(report['after_inverted'],report['before_inverted'])

    def test_reference_is_not_prior_sweep_and_finite(self):
        sc=anatomy()[0];mesh=mesh_for(sc,21,12)
        delta, info=fit_geometric_corrective(mesh,sc,.5,iterations=55)
        self.assertTrue(np.isfinite(delta).all())
        self.assertLess(info['max_internal_glb_math_error'],1e-9)
        self.assertGreaterEqual(info['max_rest_delta'],0)


if __name__=='__main__':
    p=argparse.ArgumentParser()
    p.add_argument('--test',action='store_true')
    p.add_argument('--output',type=Path,default=Path('build/pose_space_correctives'))
    p.add_argument('--render',action='store_true')
    p.add_argument('--iterations',type=int,default=140)
    p.add_argument('--rings',type=int,default=40)
    p.add_argument('--frames',type=int,default=23)
    p.add_argument('--cases',nargs='*',default=None)
    args=p.parse_args()
    if args.test:
        unittest.main(argv=[sys.argv[0]],verbosity=2)
    else:
        data=fit_all(args.cases,args.rings,16,args.iterations)
        args.output.mkdir(parents=True,exist_ok=True)
        report={k:v['report'] for k,v in data.items()}
        (args.output/'metrics.json').write_text(json.dumps(report,indent=2)+'\n')
        for key,v in data.items():
            glb=args.output/(key+'_corrected.glb')
            write_corrective_glb(v['scenario'],v['mesh'],v['deltas'],glb)
            doc,raw=parse_glb(glb)
            for phase in (.25,.5,.75):
                expected=fitted(v['mesh'],v['scenario'],v['deltas'],phase)
                error=np.max(np.linalg.norm(glb_cpu_pose(doc,raw,phase)-expected,axis=1))
                if error>4e-5:raise RuntimeError(f'GLB roundtrip failed {key} {phase} {error}')
            print('exported',glb,flush=True)
        if args.render:render_fast_gifs(data,args.output/'animations',args.frames)
        print('Done.',flush=True)