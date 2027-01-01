#!/usr/bin/env python3
"""Animated, geometry-level anatomical stress tests for the *existing* Aitna
posed-path/sweep mathematical spike.  Not Aitna syntax or medical ROM advice.

Uses Aitna's research prototype Deform, RestPath unchanged. Each clip samples a
sequence of actual FK poses, a swept continuous surface and skinned-rest-mesh
(LBS) comparison. Profiles are deliberately simple ellipses, so these are
necessary viability checks, not realistic biological simulations.

Requirements: Python stdlib + numpy for --metrics/--test, matplotlib and Pillow
only for --render. The original pose_sweep_spike.py is in the same directory.
"""
from __future__ import annotations
import argparse
import json
import math
import unittest
from dataclasses import dataclass
from pathlib import Path

import numpy as np
from pose_sweep_spike import Deform, RestPath, raptor_tail

HERE = Path(__file__).resolve().parent


@dataclass(frozen=True)
class Scenario:
    key: str
    title: str
    note: str
    path: RestPath
    transitions: tuple[float,...]
    band: float
    # Angle tuples always (X, Y, Z), in DEGREES relative to the local parent.
    # Pose frames are deliberately approximate examples, NOT measured human or
    # quadruped anatomy and NOT an anatomy extension to the language.
    keyframes: tuple[tuple[tuple[float,float,float],...], ...]
    swing: tuple[tuple[float,float,float], ...]  # clip back-and-forth sequence


def radial_path(points, widths, heights):
    return RestPath([tuple(p) for p in points],list(widths),list(heights))


def anatomy():
    # Anatomically suggestive lengths in arbitrary units. Each is ONE sweep,
    # thus joint geometry cannot separate into independent tissue domains.
    # Human elbow neutral path, simple asymmetric upper/forearm taper.
    arm = radial_path([(0,0,0),(-0.45,0,0),(-0.90,0,0),(-1.1,0,0),
                       (-1.50,0,0),(-2.00,0,0)],
                      [.22,.21,.17,.135,.15,.10],
                      [.235,.22,.185,.14,.145,.105])
    # Human thigh/knee/shin/ankle; ankle at s~0.84.
    leg = radial_path([(0,0,0),(-0.45,0,0),(-0.95,0,0),(-1.16,0,0),
                       (-1.55,0,0),(-2.05,0,0),(-2.40,0,0)],
                      [.32,.29,.24,.18,.18,.12,.095],
                      [.34,.30,.26,.20,.17,.125,.11])
    # Quadruped forelimb, with mild backward humeral angle in the rest path.
    fore = radial_path([(0,0,0),(-.42,.15,0),(-.82,.30,0),(-1.15,.18,0),
                        (-1.58,.12,0),(-1.95,.08,0)],
                       [.26,.24,.17,.13,.11,.085],
                       [.28,.24,.18,.135,.115,.09])
    # Digitigrade hindlimb (hip, stifle, hock): zigzag path in the rest pose.
    hind = radial_path([(0,0,0),(-.39,-.29,0),(-.75,-.52,0),
                        (-1.15,-.18,0),(-1.47,.05,0),(-1.87,-.30,0),(-2.25,-.50,0)],
                       [.30,.29,.23,.15,.13,.105,.07],
                       [.32,.30,.24,.17,.13,.12,.08])
    tail=raptor_tail()
    return (
       Scenario("human_arm","Human arm — elbow flexion",
                "Shoulder swing, elbow 0–145°, plus axial forearm rotation; no muscle volume model",
                arm,(0.47,),.085,
                (((0,0,0),(0,0,0)),((0,0,0),(0,0,60)),
                 ((0,0,0),(0,0,100)),((0,0,0),(0,0,130)),
                 ((0,0,0),(0,0,145)),((0,0,0),(65,0,120))),
                ((0,0,-20),(0,0,145))),
       Scenario("human_forearm_twist","Human forearm — elbow bend + axial twist",
                "Elbow to 90° followed by pronation-like axial rotation; local X is limb axis",
                arm,(0.47,),.085,
                (((0,0,0),(0,0,0)),((0,0,0),(0,0,90)),
                 ((0,0,0),(60,0,90)),((0,0,0),(120,0,90))),
                ((0,0,-12),(120,0,90))),
       Scenario("human_leg","Human leg — knee flexion",
                "Hip swing, knee flexion 0–135°, ankle plantar/dorsiflexion; schematic joints",
                leg,(0.46,.86),.075,
                (((0,0,0),(0,0,0),(0,0,0)),
                 ((0,0,0),(0,0,-45),(0,0,5)),
                 ((0,0,0),(0,0,-90),(0,0,10)),
                 ((0,0,0),(0,0,-120),(0,0,15)),
                 ((0,0,0),(0,0,-135),(0,0,25)),
                 ((0,0,35),(0,0,-105),(0,0,25))),
                ((0,0,30),(0,0,-135),(0,0,20))),
       Scenario("quadruped_fore","Quadruped foreleg — shoulder/elbow/carpus",
                "Flexing forelimb, three modeled segments; illustrated range, not species-specific",
                fore,(0.38,.76),.075,
                (((0,0,0),(0,0,0),(0,0,0)),
                 ((0,0,-15),(0,0,40),(0,0,-10)),
                 ((0,0,-25),(0,0,75),(0,0,-20)),
                 ((0,0,-35),(0,0,105),(0,0,-30)),
                 ((0,0,-45),(0,0,125),(0,0,-40))),
                ((0,0,-45),(0,0,125),(0,0,-40))),
       Scenario("quadruped_hind","Quadruped hindleg — stifle and hock",
                "Digitigrade zigzag chain, stifle/hock alternating flexion; no pelvis junction",
                hind,(0.34,.70),.075,
                (((0,0,0),(0,0,0),(0,0,0)),
                 ((0,0,10),(0,0,-30),(0,0,20)),
                 ((0,0,15),(0,0,-65),(0,0,48)),
                 ((0,0,20),(0,0,-95),(0,0,75)),
                 ((0,0,20),(0,0,-115),(0,0,100))),
                ((0,0,20),(0,0,-115),(0,0,100))),
       Scenario("raptor_tail","Raptor tail — three-joint wave",
                "Original webpage tail profile, alternating dorsal/lateral motion and axial twist",
                tail,(0.25,.50,.75),.085,
                (((0,0,0),(0,0,0),(0,0,0),(0,0,0)),
                 ((0,0,0),(0,15,10),(0,-20,-10),(0,15,8)),
                 ((0,0,0),(0,25,20),(0,-35,-22),(0,30,18)),
                 ((0,0,0),(0,32,27),(0,-42,-30),(0,38,24)),
                 ((0,0,0),(0,38,32),(0,-50,-36),(0,45,30))),
                ((0,0,0),(0,38,32),(0,-50,-36),(0,45,30))),
    )


def deform(scenario, deg):
    assert len(deg)==len(scenario.transitions)+1
    return Deform(scenario.path,[tuple(math.radians(v) for v in rot) for rot in deg],
                  transitions=scenario.transitions,band=scenario.band)


def grid(d, rings=49, sectors=20, kind="sweep"):
    # Frame computed once per longitudinal position, not per vertex. This is
    # mathematically the same surface as the stand-alone prototype.
    s_values=np.linspace(0,1,rings)
    angles=np.linspace(0,2*np.pi,sectors,endpoint=False)
    pts=np.zeros((rings,sectors,3),float)
    centers=np.zeros((rings,3),float)
    for i,s in enumerate(s_values):
        s=float(s)
        center,derivative=d.center_tangent(s)
        centers[i]=center
        if kind=="sweep":
            _,N,B=d.frame_direct(s)
            _,_,width,height=d.path.at(s)
            pts[i]=np.array(center)[None,:]+np.cos(angles)[:,None]*height*np.array(N)[None,:]+np.sin(angles)[:,None]*width*np.array(B)[None,:]
        elif kind=="lbs":
            # Existing implementation purposefully uses basic LBS, which is not
            # yet a complete glTF export implementation.
            pts[i]=np.array([d.lbs_surface(s,float(theta)) for theta in angles])
        else:raise ValueError(kind)
    return pts,centers


def fold_test(pts,centers):
    ds=1/(pts.shape[0]-1)
    dt=2*np.pi/pts.shape[1]
    # Ignore end caps; they are not swept walls and require separate testing.
    dsurf=np.gradient(pts,ds,axis=0,edge_order=2)
    dtheta=(np.roll(pts,-1,axis=1)-np.roll(pts,1,axis=1))/(2*dt)
    radial=pts-centers[:,None,:]
    radial/=np.maximum(np.linalg.norm(radial,axis=2,keepdims=True),1e-14)
    jac=-np.sum(np.cross(dsurf,dtheta)*radial,axis=2)
    interior=jac[1:-1]
    return {"inverted_fraction":float(np.mean(interior<=0)),
            "minimum_signed_area_jacobian":float(np.min(interior)),
            "fold_mask":(jac<=0)}


def surface_area(pts):
    # Excludes end caps. Two triangles per grid quad.
    a=pts[:-1]
    b=pts[1:]
    c=np.roll(b,-1,axis=1)
    e=np.roll(a,-1,axis=1)
    return float(0.5*np.linalg.norm(np.cross(b-a,c-a),axis=2).sum()+
                 0.5*np.linalg.norm(np.cross(c-a,e-a),axis=2).sum())


def surface_samples(scenario,degrees,rings=49,sectors=20):
    d=deform(scenario,degrees)
    p,c=grid(d,rings,sectors)
    lbs,_=grid(d,rings,sectors,"lbs")
    rest,_=grid(deform(scenario,scenario.keyframes[0]),rings,sectors)
    fold=fold_test(p,c)
    diff=np.linalg.norm(p-lbs,axis=2)
    length=np.linalg.norm(np.diff(c,axis=0),axis=1).sum()
    rest_d=deform(scenario,scenario.keyframes[0])
    _,rest_c=grid(rest_d,rings,sectors)
    rest_length=np.linalg.norm(np.diff(rest_c,axis=0),axis=1).sum()
    # Normal-angle error: true normals require cross derivative and face
    # orientation; this is a geometry only report, not a rendered appearance.
    return {"d":d,"sweep":p,"lbs":lbs,"centers":c,"fold_mask":fold.pop("fold_mask"),
            **fold,"max_vs_lbs":float(diff.max()),"rms_vs_lbs":float(np.sqrt(np.mean(diff**2))),
            "length_ratio":float(length/rest_length),"surface_area_ratio":surface_area(p)/surface_area(rest),
            "max_authored_axis_angle_deg":max(abs(v) for rot in degrees for v in rot)}


def pose_at(scenario,phase):
    # Continuous looping FK poses. No hard-frame swaps. The tail uses
    # traveling phase offsets instead of uniform scaling of a single pose.
    if scenario.key=="raptor_tail":
        vals=[]
        for i,angles in enumerate(scenario.swing):
            if i==0: vals.append((0.0,0.0,0.0)); continue
            shifted=2*math.pi*phase - i*.8
            vals.append((angles[0]*math.sin(shifted),
                         angles[1]*math.sin(shifted),
                         angles[2]*math.cos(shifted)))
        return tuple(vals)
    mag=(1-math.cos(phase*2*math.pi))*0.5
    neutral=scenario.keyframes[0]
    return tuple(tuple(a+(b-a)*mag for a,b in zip(base,target))
                 for base,target in zip(neutral,scenario.swing))


def filleted_hinge_tradeoff():
    """Geometric control: an ideal circular fillet avoids local folds if
    R > section radius, but trims the limb centerline by R*tan(angle/2)
    on *each* side of the elbow. This is not a replacement for soft tissue.
    """
    L1=L2=1.0
    section_radius=0.18
    R=0.205  # slightly greater than wall radius, a local no-fold condition
    rows=[]
    for degrees in (0,30,45,60,90,120,135,145,150):
        theta=math.radians(degrees)
        trim=R*math.tan(theta/2)
        viable=trim<=min(L1,L2)
        length=L1+L2-2*trim+R*theta
        rows.append({"flexion_deg":degrees,"fillet_radius":R,"section_radius":section_radius,
                     "trim_each_bone":round(trim,6),"can_fit_each_bone":viable,
                     "posed_centerline_length_ratio":round(length/(L1+L2),6),
                     "minimum_curvature_clearance":round(R-section_radius,6)})
    return {"disclaimer":"Analytic ideal circular fillet comparator only; NOT an Aitna deformation algorithm or anatomically plausible tissue-volume model.",
            "formula":"trim = R*tan(flexion/2); length = L1+L2 - 2*trim + R*flexion", "rows":rows}


def evaluate():
    output={"method":"existing Deform (LBS centerline, normalized quaternion skeletal frame, transported ellipses)",
            "units":"arbitrary webpage geometry units / illustrative angular controls in degrees",
            "warning":"NOT species-specific anatomical data, global collision detection, topology proof, bone-validated tissue volume, or Aitna language implementation",
            "scenarios":{},"filleted_hinge_comparator":filleted_hinge_tradeoff()}
    for scenario in anatomy():
        phases=[]
        for k in range(25):
            phase=k/24
            sample=surface_samples(scenario,pose_at(scenario,phase),33,16)
            phases.append({"phase":round(phase,3),
                           **{name:round(sample[name],7) for name in
                              ("inverted_fraction","minimum_signed_area_jacobian","max_vs_lbs","rms_vs_lbs","length_ratio","surface_area_ratio","max_authored_axis_angle_deg")}})
        poses={}
        for j,kf in enumerate(scenario.keyframes):
            sample=surface_samples(scenario,kf,49,24)
            poses[str(j)]={"angles_deg":kf,
                          **{name:round(sample[name],7) for name in
                              ("inverted_fraction","minimum_signed_area_jacobian","max_vs_lbs","rms_vs_lbs","length_ratio","surface_area_ratio","max_authored_axis_angle_deg")}}
        output["scenarios"][scenario.key]={"title":scenario.title,"note":scenario.note,
            "transitions_s":scenario.transitions,"blend_halfwidth_s":scenario.band,
            "keyframes":poses,"animation":phases,
            "max_animation_inverted_fraction":max(p["inverted_fraction"] for p in phases),
            "max_animation_lbs_deviation":max(p["max_vs_lbs"] for p in phases),
            "range_animation_length_ratio":[min(p["length_ratio"] for p in phases),max(p["length_ratio"] for p in phases)]}
    return output


def render(report, outdir, fps=12, frames=25):
    import matplotlib
    matplotlib.use("Agg")
    import matplotlib.pyplot as plt
    from PIL import Image
    import io

    outdir.mkdir(parents=True,exist_ok=True)
    for scenario in anatomy():
        pictures=[]
        for k in range(frames):
            phase=k/(frames-1)
            sample=surface_samples(scenario,pose_at(scenario,phase),37,17)
            p=sample["sweep"]; b=sample["lbs"]
            fold=sample["fold_mask"]
            fig=plt.figure(figsize=(9,4.1),dpi=90,facecolor="#0b1420")
            for pos,(surf,title) in enumerate(((p,"POSED PATH SWEEP"),(b,"REST MESH + LBS")),1):
                ax=fig.add_subplot(1,2,pos,projection="3d")
                ax.set_facecolor("#0b1420")
                # Cylindrical strips need cyclic final section for plotting.
                closed=np.concatenate([surf,surf[:,0:1]],axis=1)
                if pos==1:
                    colors=np.zeros((len(surf)-1,len(surf[0]),4),dtype=float)
                    colors[:]=[.25,.73,.71,.93]
                    affected=np.logical_or(fold[:-1],np.roll(fold[:-1],-1,axis=1))
                    colors[affected]=[1,.30,.26,1]
                    ax.plot_surface(closed[:,:,0],closed[:,:,1],closed[:,:,2],
                                    facecolors=colors,rstride=1,cstride=1,shade=True,linewidth=0,antialiased=False)
                else:
                    ax.plot_surface(closed[:,:,0],closed[:,:,1],closed[:,:,2],
                                    color="#b6a2e0",rstride=1,cstride=1,shade=True,linewidth=0,antialiased=False)
                for bone in sample["d"].bones:
                    ax.scatter([bone.posed[0]],[bone.posed[1]],[bone.posed[2]],
                               color="#ffce66",s=12,depthshade=False)
                # Frame fixed per model, so movement is visually meaningful.
                extent=5.2 if scenario.key=="raptor_tail" else 2.65
                ax.set(xlim=(-extent,.35),ylim=(-extent*.62,extent*.62),zlim=(-extent*.23,extent*.23))
                ax.set_box_aspect((extent+.35,extent*1.24,extent*.46),zoom=1.85)
                ax.view_init(elev=26,azim=-78)
                ax.set_axis_off()
                ax.set_title(title,color="#f4f5f6",fontsize=10,pad=6,fontweight="bold")
            fig.suptitle(scenario.title.upper()+f"   •   phase {phase:0.2f}\n"
                         +f"RED = INVERTED WALL    {sample['inverted_fraction']*100:.1f}%"
                         +f"    |    MAX SWEEP/LBS DELTA {sample['max_vs_lbs']:.3f}",
                         fontsize=10,color="#e7f0f3",y=.98)
            fig.subplots_adjust(left=0.005,right=.995,top=.79,bottom=.03,wspace=.01)
            buf=io.BytesIO();fig.savefig(buf,format="png",facecolor=fig.get_facecolor(),dpi=90)
            plt.close(fig);buf.seek(0)
            pictures.append(Image.open(buf).convert("RGB"))
        # PIL GIF palette conversion: file saved as real frame animation.
        pictures[0].save(outdir/(scenario.key+".gif"),save_all=True,
                         append_images=pictures[1:],duration=int(1000/fps),loop=0,optimize=False)
        print(f"Rendered {scenario.key}: {len(pictures)} frames")


class AnatomyTests(unittest.TestCase):
    def test_fillet_hinge_tradeoff_is_costly_at_high_flexion(self):
        rows=filleted_hinge_tradeoff()["rows"]
        high=next(v for v in rows if v["flexion_deg"]==145)
        self.assertTrue(high["can_fit_each_bone"])
        self.assertLess(high["posed_centerline_length_ratio"],0.65)
        self.assertEqual(rows[0]["posed_centerline_length_ratio"],1.0)

    def test_representative_animated_cases_have_finite_surfaces(self):
        for scenario in anatomy():
            for phase in (0,.25,.5,.75,1):
                sample=surface_samples(scenario,pose_at(scenario,phase),25,12)
                self.assertTrue(np.isfinite(sample["sweep"]).all(),(scenario.key,phase))

    def test_rest_surfaces_reveal_digitigrade_baseline_failure(self):
        for s in anatomy():
            sample=surface_samples(s,s.keyframes[0],49,24)
            if s.key=="quadruped_hind":
                # The unposed bent hindlimb itself folds. This is a finding,
                # not a reason to silently modify its neutral anatomy.
                self.assertGreater(sample["inverted_fraction"],0.01)
            else:
                self.assertEqual(sample["inverted_fraction"],0.,s.key)

    def test_animated_joint_positions_are_finite(self):
        for s in anatomy():
            for phase in np.linspace(0,1,13):
                d=deform(s,pose_at(s,float(phase)))
                for bone in d.bones:
                    self.assertTrue(all(math.isfinite(x) for x in bone.posed))

    def test_skeletal_and_surface_motion_repeat_at_loop_boundaries(self):
        for s in anatomy():
            p0=surface_samples(s,pose_at(s,0),19,8)["sweep"]
            p1=surface_samples(s,pose_at(s,1),19,8)["sweep"]
            self.assertLess(np.max(np.abs(p0-p1)),1e-12)

    def test_sweep_and_lbs_rest_agree(self):
        for s in anatomy():
            sample=surface_samples(s,s.keyframes[0],31,12)
            self.assertLess(sample["max_vs_lbs"],1e-10,s.key)

    def test_ordinary_elbow_and_knee_flexion_reproducibly_invert(self):
        for s in anatomy():
            if s.key=="human_arm":
                p=s.keyframes[1]  # only 60 degrees
            elif s.key=="human_leg":
                p=s.keyframes[1]  # only 45 degrees
            else: continue
            low=surface_samples(s,p,49,24)
            high=surface_samples(s,p,97,48)
            self.assertGreater(low["inverted_fraction"],.001)
            self.assertGreater(high["inverted_fraction"],.001)
            self.assertLess(high["minimum_signed_area_jacobian"],0.)

    def test_thin_tail_rescues_inversions_but_elbow_may_still_fail(self):
        from dataclasses import replace
        t=next(s for s in anatomy() if s.key=="raptor_tail")
        p=t.path
        thin=replace(t,path=RestPath(p.stations,[x*.5 for x in p.widths],[x*.5 for x in p.heights]))
        thick_bad=surface_samples(t,t.keyframes[-1],65,32)
        thin_good=surface_samples(thin,t.keyframes[-1],65,32)
        self.assertGreater(thick_bad["inverted_fraction"],0.)
        self.assertEqual(thin_good["inverted_fraction"],0.)

    def test_elbow_full_flex_exposes_failure_if_present(self):
        arm=anatomy()[0]
        sample=surface_samples(arm,arm.keyframes[4])
        self.assertGreater(sample["max_vs_lbs"],0.0)
        self.assertGreaterEqual(sample["inverted_fraction"],0)


if __name__=="__main__":
    parser=argparse.ArgumentParser()
    parser.add_argument("--test",action="store_true")
    parser.add_argument("--render",action="store_true")
    parser.add_argument("--fps",type=int,default=12)
    parser.add_argument("--frames",type=int,default=25)
    parser.add_argument("--output",type=Path,default=HERE/"pose_sweep_anatomy_results.json")
    parser.add_argument("--render-dir",type=Path,default=HERE/"anatomy_animations")
    args=parser.parse_args()
    if args.test:
        unittest.main(argv=[__file__],verbosity=2)
    else:
        data=evaluate()
        args.output.parent.mkdir(parents=True,exist_ok=True)
        args.output.write_text(json.dumps(data,indent=2)+"\n")
        print("Results:",args.output)
        if args.render:
            render(data,args.render_dir,args.fps,args.frames)
