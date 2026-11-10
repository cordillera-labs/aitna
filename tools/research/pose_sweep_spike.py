#!/usr/bin/env python3
"""Stdlib-only probe for posed path sweeps as an Aitna denotation candidate.

Standalone research prototype, NOT an implementation of the Aitna language.
Units follow the source web raptor's arbitrary model scale; angles are radians.

The posed centerline is LBS of a rest Hermite path driven by FK bone frames.
Surface option A (direct) blends skeletal orientations and corrects to the
analytic posed tangent. Option B (RMF) transports one frame along the path.
The direct surface has stable (s, theta) labels; the RMF approximation depends
on sampling density and cannot reproduce pure skeletal roll without a new law.
"""
from __future__ import annotations

import argparse
import json
import math
import unittest
from dataclasses import dataclass

V = tuple[float, float, float]
Q = tuple[float, float, float, float]  # quaternion w x y z
ZERO: V = (0.0, 0.0, 0.0)
UP: V = (0.0, 1.0, 0.0)
IDENTITY: Q = (1.0, 0.0, 0.0, 0.0)


def add(a: V, b: V) -> V:
    return (a[0]+b[0], a[1]+b[1], a[2]+b[2])


def sub(a: V, b: V) -> V:
    return (a[0]-b[0], a[1]-b[1], a[2]-b[2])


def mul(a: V, k: float) -> V:
    return (a[0]*k, a[1]*k, a[2]*k)


def dot(a: V, b: V) -> float:
    return a[0]*b[0]+a[1]*b[1]+a[2]*b[2]


def cross(a: V, b: V) -> V:
    return (a[1]*b[2]-a[2]*b[1], a[2]*b[0]-a[0]*b[2], a[0]*b[1]-a[1]*b[0])


def norm(a: V) -> float:
    return math.sqrt(dot(a, a))


def unit(a: V) -> V:
    length = norm(a)
    if length < 1e-12:
        raise ValueError("Undefined frame: zero-length tangent or normal")
    return mul(a, 1.0 / length)


def quat(axis: V, angle: float) -> Q:
    axis = unit(axis)
    half = angle/2.0
    return (math.cos(half), *(mul(axis, math.sin(half))))


def qmul(a: Q, b: Q) -> Q:
    w,x,y,z = a
    W,X,Y,Z = b
    return (w*W-x*X-y*Y-z*Z, w*X+x*W+y*Z-z*Y,
            w*Y-x*Z+y*W+z*X, w*Z+x*Y-y*X+z*W)


def qrot(q: Q, v: V) -> V:
    t = mul(cross((q[1],q[2],q[3]), v), 2.0)
    return add(v, add(mul(t, q[0]), cross((q[1],q[2],q[3]), t)))


def shortest_arc(a: V, b: V) -> Q:
    """Minimal rotation mapping unit a to unit b; antiparallel requires a policy."""
    a,b = unit(a), unit(b)
    d = max(-1.0, min(1.0, dot(a,b)))
    if d > 1.0-1e-12:
        return IDENTITY
    if d < -1.0+1e-10:
        # No unique minimum axis; this choice can become discontinuous!
        orth = cross(a, UP if abs(dot(a, UP)) < 0.9 else (0.0, 0.0, 1.0))
        return quat(orth, math.pi)
    v = cross(a,b)
    result = (1.0+d,v[0],v[1],v[2])
    factor = 1.0/math.sqrt(sum(x*x for x in result))
    return tuple(x*factor for x in result)  # type: ignore[return-value]


def chord_s(points: list[V]) -> list[float]:
    ds = [norm(sub(b,a)) for a,b in zip(points,points[1:])]
    total = sum(ds)
    return [0.0] + [sum(ds[:i+1])/total for i in range(len(ds))]


@dataclass
class RestPath:
    stations: list[V]
    widths: list[float]
    heights: list[float]

    def __post_init__(self) -> None:
        self.times = chord_s(self.stations)
        self.slopes = []
        for i in range(len(self.stations)):
            lo, hi = max(0,i-1), min(len(self.stations)-1,i+1)
            self.slopes.append(mul(sub(self.stations[hi],self.stations[lo]),
                                   1/(self.times[hi]-self.times[lo])))

    def at(self, s: float) -> tuple[V,V,float,float]:
        s = max(0.0, min(1.0, s))
        i = len(self.times)-2
        for j in range(len(self.times)-1):
            if s <= self.times[j+1]:
                i=j; break
        low,high = self.times[i:i+2]
        h = high-low
        t = (s-low)/h
        a,b = self.stations[i:i+2]
        ma,mb = self.slopes[i:i+2]
        t2,t3 = t*t,t*t*t
        p = add(add(mul(a,2*t3-3*t2+1), mul(ma,(t3-2*t2+t)*h)),
                add(mul(b,-2*t3+3*t2),mul(mb,(t3-t2)*h)))
        dp = mul(add(add(mul(a,6*t2-6*t),mul(ma,(3*t2-4*t+1)*h)),
                     add(mul(b,-6*t2+6*t),mul(mb,(3*t2-2*t)*h))),1.0/h)
        width = self.widths[i]*(1-t)+self.widths[i+1]*t
        height = self.heights[i]*(1-t)+self.heights[i+1]*t
        return p,dp,width,height


def raptor_tail() -> RestPath:
    # Reversed, root to tip, from the attached dinosaur-earth.html hull.
    return RestPath(
        [(0.05,0.00,0.0),(-0.78,0.04,0.0),(-1.55,0.15,0.0),
         (-2.35,0.30,0.0),(-3.15,0.50,0.0),(-3.95,0.78,0.0),(-4.70,1.12,0.0)],
        [0.62,0.50,0.33,0.24,0.17,0.11,0.05],
        [0.82,0.64,0.45,0.32,0.22,0.13,0.05]
    )


def straight_tail() -> RestPath:
    return RestPath([(0,0,0),(-2,0,0),(-4,0,0)], [.35,.35,.35],[.35,.35,.35])


@dataclass
class Bone:
    pivot: V
    posed: V
    rotation: Q


class Deform:
    def __init__(self, path: RestPath, angles: list[tuple[float,float,float]],
                 transitions=(0.25,0.50,0.75), band=0.085):
        assert len(angles)==len(transitions)+1
        self.path=path
        self.transitions=transitions
        self.band=band
        rest_pivots = [path.at(s)[0] for s in (0.0, *transitions)]
        self.bones=[]
        for i,(ax,ay,az) in enumerate(angles):
            local=qmul(qmul(quat((1,0,0),ax),quat((0,1,0),ay)),quat((0,0,1),az))
            if i==0:
                rotation=local
                posed=rest_pivots[0]
            else:
                parent=self.bones[i-1]
                posed=add(parent.posed,qrot(parent.rotation,sub(rest_pivots[i],parent.pivot)))
                rotation=qmul(parent.rotation,local)
            self.bones.append(Bone(rest_pivots[i],posed,rotation))

    def weights(self,s:float)->tuple[list[float],list[float]]:
        cuts=[]; deriv=[]
        for at in self.transitions:
            x=(s-(at-self.band))/(2*self.band)
            if x<=0: v,d=0.,0.
            elif x>=1: v,d=1.,0.
            else: v,d=x*x*(3-2*x),6*x*(1-x)/(2*self.band)
            cuts.append(v);deriv.append(d)
        weights=[1-cuts[0]]
        slopes=[-deriv[0]]
        for i in range(1,len(cuts)):
            weights.append(cuts[i-1]*(1-cuts[i]))
            slopes.append(deriv[i-1]*(1-cuts[i])-cuts[i-1]*deriv[i])
        weights.append(cuts[-1]);slopes.append(deriv[-1])
        return weights,slopes

    def transformed(self,i:int,p:V)->V:
        bone=self.bones[i]
        return add(bone.posed,qrot(bone.rotation,sub(p,bone.pivot)))

    def center_tangent(self,s:float)->tuple[V,V]:
        p,dp,_,_=self.path.at(s)
        w,dw=self.weights(s)
        center=ZERO;tangent=ZERO
        for i in range(len(self.bones)):
            transformed=self.transformed(i,p)
            center=add(center,mul(transformed,w[i]))
            tangent=add(tangent,add(mul(qrot(self.bones[i].rotation,dp),w[i]),
                                    mul(transformed,dw[i])))
        return center,tangent

    def frame_direct(self,s:float)->tuple[V,V,V]:
        # A sampling-independent option: normalized quaternion blend of FK
        # orientations, then a minimal correction to the true posed tangent.
        _,rest_t,_,_=self.path.at(s)
        _,posed_t=self.center_tangent(s)
        T0=unit(rest_t);T=unit(posed_t)
        N0=unit(sub(UP,mul(T0,dot(UP,T0))))
        w,_=self.weights(s)
        q0=self.bones[0].rotation
        components=[0.0,0.0,0.0,0.0]
        for weight,bone in zip(w,self.bones):
            q=bone.rotation
            if sum(a*b for a,b in zip(q,q0))<0: q=tuple(-v for v in q)
            for i in range(4):components[i]+=weight*q[i]
        magnitude=math.sqrt(sum(v*v for v in components))
        if magnitude<1e-10: raise ValueError("Antipodal bone quaternion blend")
        q=tuple(v/magnitude for v in components)
        mapped_t=qrot(q,T0)
        correction=shortest_arc(mapped_t,T)
        N=qrot(correction,qrot(q,N0))
        N=unit(sub(N,mul(T,dot(N,T))))
        B=unit(cross(T,N))
        return T,N,B

    def frame_rmf(self,s:float,steps:int=128)->tuple[V,V,V]:
        # Transport a frame from the base along the posed centerline. Pure RMF
        # has no information about axial bone rotations beyond those that move
        # the centerline. This is deliberately *not* the default deformation.
        T,N,B=self.frame_direct(0.0)
        if s<=0.0:return T,N,B
        for i in range(1,steps+1):
            end=s*i/steps
            _,tangent=self.center_tangent(end)
            next_t=unit(tangent)
            q=shortest_arc(T,next_t)
            N=qrot(q,N)
            N=unit(sub(N,mul(next_t,dot(N,next_t))))
            T=next_t
            B=unit(cross(T,N))
        return T,N,B

    def surface(self,s:float,theta:float,method:str="direct",steps:int=128)->V:
        center,_=self.center_tangent(s)
        _,_,width,height=self.path.at(s)
        T,N,B=(self.frame_direct(s) if method=="direct" else self.frame_rmf(s,steps))
        return add(center,add(mul(N,height*math.cos(theta)),mul(B,width*math.sin(theta))))

    def lbs_surface(self,s:float,theta:float)->V:
        # Conventional skinning of a rest surface; an *approximation*, not our
        # exact posed path sweep. Bone weights are intentionally same as C(s).
        p,dp,width,height=self.path.at(s)
        T=unit(dp);N=unit(sub(UP,mul(T,dot(T,UP))));B=unit(cross(T,N))
        rest=add(p,add(mul(N,height*math.cos(theta)),mul(B,width*math.sin(theta))))
        w,_=self.weights(s)
        out=ZERO
        for i,weight in enumerate(w):out=add(out,mul(self.transformed(i,rest),weight))
        return out


def length(d:Deform,segments=800):
    p=d.center_tangent(0)[0];total=0.0
    for i in range(1,segments+1):
        q=d.center_tangent(i/segments)[0]
        total+=norm(sub(q,p));p=q
    return total


def curvature_margin(d:Deform,segments=450):
    # kappa*max(width,height) is an illustrative LOCAL tube fold heuristic.
    # It is not a self-intersection proof for an arbitrary sweep/ellipse.
    high=0.
    for i in range(1,segments):
        s=i/segments;ds=1/segments
        _,v0=d.center_tangent(s-ds)
        _,vm=d.center_tangent(s)
        _,v1=d.center_tangent(s+ds)
        if norm(vm)<1e-9:return float('inf')
        du=mul(sub(unit(v1),unit(v0)),1/(2*ds))
        k=norm(cross(vm,du))/(norm(vm)**2)
        _,_,w,h=d.path.at(s)
        high=max(high,k*max(w,h))
    return high


def mesh_interpolation_error(d:Deform, rings:int, sectors:int)->float:
    """Error when a renderer approximates the continuous S(s, theta) by
    bilinear interpolation of a regular tessellation in the SAME coordinates.
    This probes meshing resolution; the denotation itself is unchanged.
    """
    max_error=0.0
    for i in range(1,20):
        s=(i+0.37)/21
        si=min(int(s*rings),rings-1)
        u=s*rings-si
        s0,s1=si/rings,(si+1)/rings
        for j in range(13):
            theta=2*math.pi*(j+0.31)/13
            t=theta/(2*math.pi)*sectors
            ti=int(t)%sectors
            v=t-ti
            t0=2*math.pi*ti/sectors
            t1=2*math.pi*(ti+1)/sectors
            p00=d.surface(s0,t0);p01=d.surface(s0,t1)
            p10=d.surface(s1,t0);p11=d.surface(s1,t1)
            p=add(add(mul(p00,(1-u)*(1-v)),mul(p01,(1-u)*v)),
                  add(mul(p10,u*(1-v)),mul(p11,u*v)))
            max_error=max(max_error,norm(sub(p,d.surface(s,theta))))
    return max_error


def local_surface_folds(d:Deform, stations=61, sections=24):
    """Finite-difference local oriented-Jacobian diagnostic, not global topology.

    Negative means the parameterized surface's local normal reverses relative
    to its authored outward elliptical radial direction. This is a *measured*
    local inversion, distinct from the curvature-radius warning above.
    """
    flips=0
    total=0
    min_signed=float('inf')
    ds=1e-4
    dtheta=1e-4
    for i in range(1,stations):
        s=i/stations
        center=d.center_tangent(s)[0]
        for j in range(sections):
            theta=2*math.pi*j/sections
            at=d.surface(s,theta)
            radial=unit(sub(at,center))
            along=mul(sub(d.surface(s+ds,theta),d.surface(s-ds,theta)),1/(2*ds))
            around=mul(sub(d.surface(s,theta+dtheta),d.surface(s,theta-dtheta)),1/(2*dtheta))
            signed=-dot(cross(along,around),radial)
            min_signed=min(min_signed,signed)
            flips+=signed<=0
            total+=1
    return {"inverted_fraction":round(flips/total,6),
            "minimum_signed_area_jacobian":round(min_signed,6)}


def metrics(d:Deform,reference:Deform):
    gap_sum=0.;gap_max=0.;normal_flips=0;min_tangent=1e30
    previous=None
    num=0
    for i in range(81):
        s=i/80
        _,t=d.center_tangent(s)
        min_tangent=min(min_tangent,norm(t))
        _,N,_=d.frame_direct(s)
        if previous is not None and dot(N,previous)<0:normal_flips+=1
        previous=N
        for j in range(24):
            theta=2*math.pi*j/24
            err=norm(sub(d.surface(s,theta),d.lbs_surface(s,theta)))
            gap_sum+=err*err
            gap_max=max(gap_max,err)
            num+=1
    rest_l=length(reference)
    folds=local_surface_folds(d)
    return {
        "centerline_length_ratio": round(length(d)/rest_l,6),
        "minimum_posed_tangent_norm": round(min_tangent,6),
        "max_curvature_times_radius": round(curvature_margin(d),6),
        "adjacent_direct_frame_flips":normal_flips,
        "lbs_vs_sweep_rms":round(math.sqrt(gap_sum/num),6),
        "lbs_vs_sweep_max":round(gap_max,6),
        **folds,
    }


REST = [(0.,0.,0.)]*4
GENTLE = [(0.,0.,0.),(0.,0.13,0.12),(0.,-0.20,-0.13),(0.,0.16,0.15)]
STRONG = [(0.,0.,0.),(0.,0.66,0.55),(0.,-1.03,-0.77),(0.,0.90,0.67)]
FOLD = [(0.,0.,0.),(0.,0.,1.7),(0.,0.,1.7),(0.,0.,0.6)]
AXIAL = [(0.,0.,0.),(1.1,0.,0.),(0.7,0.,0.),(-0.45,0.,0.)]


def rotation_degree_mapping(angles, scale: float):
    """Report local FK controls, NOT vertebral limits or physical bend angles.

    `scale` multiplies each Euler-like angular input in radians before local
    X→Y→Z quaternion composition. The geodesic local SO(3) angle is the
    shortest rotation from identity; it is not a dorsoventral-flexion measure.
    """
    if not math.isfinite(scale) or scale < 0:
        raise ValueError("Amplitudes must be finite and nonnegative")
    result=[]
    for index, (x,y,z) in enumerate(angles):
        x,y,z=x*scale,y*scale,z*scale
        q=qmul(qmul(quat((1,0,0),x),quat((0,1,0),y)),quat((0,0,1),z))
        angle=2*math.acos(min(1.0,abs(q[0])))
        result.append({
            "control": index,
            "pivot_s": (0.0,0.25,0.50,0.75)[index],
            "local_xyz_deg": [round(math.degrees(value),3) for value in (x,y,z)],
            "local_so3_angle_deg": round(math.degrees(angle),3),
        })
    return result


class SpikeTests(unittest.TestCase):
    def setUp(self):
        self.path=raptor_tail()
        self.rest=Deform(self.path,REST)

    def test_amplitude_is_rotation_scale_not_anatomical_dof_limit(self):
        rows=rotation_degree_mapping(STRONG,0.7)
        self.assertEqual([row["pivot_s"] for row in rows],[0.0,0.25,0.5,0.75])
        self.assertAlmostEqual(rows[1]["local_xyz_deg"][1],26.471,places=3)
        self.assertAlmostEqual(rows[2]["local_xyz_deg"][2],-30.882,places=3)
        self.assertGreater(rows[2]["local_so3_angle_deg"],50)
        # Composite SO(3) rotation is not the sum of Euler inputs.
        self.assertLess(rows[2]["local_so3_angle_deg"],abs(rows[2]["local_xyz_deg"][1])+abs(rows[2]["local_xyz_deg"][2]))

    def test_amplitude_rejects_nonfinite_values(self):
        for value in (float("nan"),float("inf"),-0.1):
            with self.assertRaises(ValueError):
                rotation_degree_mapping(STRONG,value)

    def test_identical_pose_matches_rest_center(self):
        for i in range(301):
            s=i/300
            expected,derivative,_,_=self.path.at(s)
            p,t=self.rest.center_tangent(s)
            self.assertLess(norm(sub(p,expected)),1e-13)
            self.assertLess(norm(sub(t,derivative)),1e-12)

    def test_weights_are_partition_of_unity_with_zero_derivative_sum(self):
        deform=Deform(self.path,STRONG)
        for i in range(1001):
            w,dw=deform.weights(i/1000)
            self.assertAlmostEqual(sum(w),1.,places=13)
            self.assertAlmostEqual(sum(dw),0.,places=12)
            self.assertTrue(all(x>=0 for x in w))

    def test_analytic_tangent_matches_finite_difference(self):
        d=Deform(self.path,STRONG)
        for i in range(2,198):
            s=i/200
            center,tangent=d.center_tangent(s)
            eps=1e-6
            fd=mul(sub(d.center_tangent(s+eps)[0],d.center_tangent(s-eps)[0]),1/(2*eps))
            # Smoothstep weights are C1, not C2, at transition endpoints.
            # Centered finite differences there have O(eps), not O(eps^2), error.
            boundaries=[at+sign*d.band for at in d.transitions for sign in (-1,1)]
            threshold=3e-5 if min(abs(s-b) for b in boundaries)<1e-4 else 3e-7
            self.assertLess(norm(sub(tangent,fd)),threshold,(s,center,tangent,fd))

    def test_frame_orthonormal_and_continuous_at_moderate_pose(self):
        d=Deform(self.path,STRONG)
        previous=None
        for i in range(801):
            T,N,B=d.frame_direct(i/800)
            self.assertLess(abs(dot(T,N)),1e-10)
            self.assertLess(abs(dot(T,B)),1e-10)
            self.assertLess(abs(dot(N,B)),1e-10)
            self.assertLess(abs(norm(B)-1),1e-10)
            if previous:self.assertGreater(dot(N,previous),0.85)
            previous=N

    def test_small_pose_perturbation_small_surface_change(self):
        angle=[list(p) for p in GENTLE]
        angle[2][1]+=1e-5
        original=Deform(self.path,GENTLE)
        perturb=Deform(self.path,[tuple(p) for p in angle])
        maximum=max(norm(sub(original.surface(i/64,2*math.pi*j/12),
                             perturb.surface(i/64,2*math.pi*j/12)))
                    for i in range(65) for j in range(12))
        self.assertLess(maximum,1.2e-4)

    def test_continuous_uv_identity_and_direct_sampling_independence(self):
        d=Deform(self.path,STRONG)
        s,theta=0.475,1.2345
        surface=d.surface(s,theta)
        self.assertEqual(surface,d.surface(s,theta))
        # In the exact parametric interpretation the surface has no mesh
        # resolution argument: its material coordinates are the same values.
        self.assertTrue(all(math.isfinite(p) for p in surface))

    def test_pure_axial_rotation_is_missing_from_rmf(self):
        path=straight_tail()
        d=Deform(path,AXIAL)
        # Both methods see the SAME centerline, but the rig's roll is absent
        # from RMF-only transport. This difference is not a numerical bug.
        center_diff=max(norm(sub(d.center_tangent(s)[0],path.at(s)[0])) for s in (0,.25,.5,.75,1))
        self.assertLess(center_diff,1e-12)
        discrepancy=norm(sub(d.surface(.6,0.0,"direct"),d.surface(.6,0.0,"rmf")))
        self.assertGreater(discrepancy,.15)

    def test_rmf_resolution_is_not_mathematically_identical(self):
        d=Deform(self.path,STRONG)
        p24=d.surface(.77,1.45,"rmf",24)
        p256=d.surface(.77,1.45,"rmf",256)
        self.assertGreater(norm(sub(p24,p256)),1e-9)
        self.assertLess(norm(sub(p24,p256)),.02)

    def test_strong_pose_has_actual_local_inversions(self):
        # Reproduce a negative result rather than pretending arbitrary poses
        # of a swept solid remain a valid manifold.
        self.assertGreater(local_surface_folds(Deform(self.path,STRONG))["inverted_fraction"],0.)

    def test_discrete_mesh_converges_to_parameterized_surface(self):
        d=Deform(self.path,GENTLE)
        coarse=mesh_interpolation_error(d,16,12)
        medium=mesh_interpolation_error(d,32,24)
        fine=mesh_interpolation_error(d,64,48)
        self.assertLess(fine,medium)
        self.assertLess(medium,coarse)

    def test_global_up_is_not_a_general_path_frame_law(self):
        # The demo uses UP to make a rest normal. Aitna's existing Framed
        # paths must provide a real authored/reference frame law instead.
        vertical=RestPath([(0,0,0),(0,2,0),(0,4,0)],
                          [.35,.35,.35],[.35,.35,.35])
        with self.assertRaises(ValueError):
            Deform(vertical,REST).frame_direct(.5)

    def test_rest_surface_has_no_local_inversions(self):
        self.assertEqual(local_surface_folds(self.rest)["inverted_fraction"],0.)

    def test_out_of_domain_has_defined_clamping(self):
        d=Deform(self.path,GENTLE)
        self.assertEqual(d.surface(-0.1,.5),d.surface(0,.5))
        self.assertEqual(d.surface(1.1,.5),d.surface(1,.5))


def run_report():
    path=raptor_tail()
    rest=Deform(path,REST)
    scenarios={"rest":REST,"gentle":GENTLE,"strong":STRONG,"fold":FOLD,"axial":AXIAL}
    results={name:metrics(Deform(path,angles),rest) for name,angles in scenarios.items()}
    d=Deform(path,STRONG)
    results["sampling_comparison"]={
        "rmf_24_vs_256_at_s_0_77":round(norm(sub(d.surface(.77,1.45,"rmf",24),d.surface(.77,1.45,"rmf",256))),9),
        "rmf_256_vs_1024_at_s_0_77":round(norm(sub(d.surface(.77,1.45,"rmf",256),d.surface(.77,1.45,"rmf",1024))),9),
        "direct_repeat_same_s_theta":d.surface(.77,1.45)==d.surface(.77,1.45)
    }
    rolled=Deform(straight_tail(),AXIAL)
    results["axial_straight_path"]={
        "max_centerline_difference_from_rest":round(max(norm(sub(rolled.center_tangent(i/100)[0],rolled.path.at(i/100)[0])) for i in range(101)),12),
        "rmf_vs_orientation_aware_surface_at_s_0_6":round(norm(sub(rolled.surface(.6,0,"rmf"),rolled.surface(.6,0,"direct"))),6)
    }
    results["mesh_tessellation_error"] = {
        f"{rings}x{sectors}":round(mesh_interpolation_error(d,rings,sectors),8)
        for rings,sectors in ((16,12),(32,24),(64,48),(128,96))
    }
    results["angular_input_mapping"] = {
        "note": "Angles are local X/Y/Z radian inputs scaled uniformly; these are coarse deformation controls, NOT validated vertebral ROM limits.",
        "reference_pose": "STRONG",
        "samples": {str(scale): rotation_degree_mapping(STRONG,scale)
                    for scale in (0.6,0.7,1.0)}
    }
    results["strong_amplitude_sweep"] = [
        {"amplitude":round(scale,2),
         "max_local_so3_angle_deg": max(row["local_so3_angle_deg"] for row in rotation_degree_mapping(STRONG,scale)),
         "curvature_radius":round(curvature_margin(Deform(path,[(a*scale,b*scale,c*scale) for a,b,c in STRONG]),200),3),
         **local_surface_folds(Deform(path,[(a*scale,b*scale,c*scale) for a,b,c in STRONG]),31,16)}
        for scale in [i/10 for i in range(16)]
    ]
    return results


if __name__ == "__main__":
    parser=argparse.ArgumentParser()
    parser.add_argument("--test",action="store_true",help="Run standard-library unit tests")
    args=parser.parse_args()
    if args.test:
        unittest.main(argv=[__file__],verbosity=2)
    else:
        print(json.dumps(run_report(),indent=2))
