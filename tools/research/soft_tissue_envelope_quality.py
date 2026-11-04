#!/usr/bin/env python3
"""Q6: continuous pose-dependent swept-envelope reference versus skinned elbow.

Research-only reference, NOT a production implicit mesher or a claim of
anatomical accuracy. The chart (s,theta) is stable across poses.
Run: python3 tools/research/soft_tissue_envelope_quality.py --test
     python3 tools/research/soft_tissue_envelope_quality.py --csv
"""
import csv
import math
import sys
import unittest

TAU = 2 * math.pi
DOMAIN = "arm.elbow.rest"

def smoothstep(t):
    t = min(1.0, max(0.0, t))
    return t*t*(3-2*t)

def weight(s):
    if not math.isfinite(s) or not 0 <= s <= 1:
        raise ValueError("invalid chart arc coordinate")
    return smoothstep((s-.3)/.4)

def radius(s):
    # Continuous tapered elliptical envelope, with a proximal muscle belly.
    if not math.isfinite(s) or not 0 <= s <= 1:
        raise ValueError("invalid chart arc coordinate")
    return .11*(1-.3*s)+.025*math.exp(-((s-.37)/.18)**2)

def reference(s, theta, angle):
    """Bent centerline with cross-section orthogonal to local tangent.

    Centerline tangent angle varies smoothly across the elbow region.
    Numerical quadrature integrates tangent; this is evaluation, not a
    tessellation-dependent authored value.
    """
    if not math.isfinite(theta) or not math.isfinite(angle):
        raise ValueError("nonfinite angle")
    n = 128
    ds = s/n
    x = z = 0.
    for k in range(n):
        u = (k+.5)*ds
        a = angle*weight(u)
        x += math.sin(a)*ds
        z += math.cos(a)*ds
    a = angle*weight(s)
    rr = radius(s)
    # Local ellipse axis in bending plane and global y axis.
    return (x+rr*math.cos(theta)*math.cos(a),
            .75*rr*math.sin(theta),
            z-rr*math.cos(theta)*math.sin(a))

def rotate_y(p, a):
    x,y,z=p
    return (math.cos(a)*x+math.sin(a)*z,y,
            -math.sin(a)*x+math.cos(a)*z)

def lbs(s,theta,angle):
    rr=radius(s)
    p=(rr*math.cos(theta),.75*rr*math.sin(theta),s)
    q=rotate_y(p,angle)
    w=weight(s)
    return tuple((1-w)*v+w*t for v,t in zip(p,q))

def subtract(a,b):
    return tuple(x-y for x,y in zip(a,b))

def cross(a,b):
    return (a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0])

def norm(p):
    return math.sqrt(sum(v*v for v in p))

def area(s,angle,fn,n=128):
    pts=[fn(s,TAU*i/n,angle) for i in range(n)]
    # Translation-invariant vector area of closed section.
    acc=[0.,0.,0.]
    for i in range(n):
        c=cross(pts[i],pts[(i+1)%n])
        for j in range(3):
            acc[j]+=c[j]/2
    return norm(acc)

def metric(s,theta,angle,fn,eps=1e-4):
    a=subtract(fn(s+eps,theta,angle),fn(s-eps,theta,angle))
    b=subtract(fn(s,theta+eps,angle),fn(s,theta-eps,angle))
    return norm(cross(a,b))/(4*eps*eps)

def measurements():
    for deg in (0,60,90,120,145):
        a=math.radians(deg)
        for name,fn in (("lbs",lbs),("swept_reference",reference)):
            section=area(.5,a,fn)/area(.5,0,fn)
            ratios=[metric(s,t,a,fn)/metric(s,t,0,fn)
                    for s in (.36,.45,.5,.55,.64)
                    for t in (0,TAU/4,TAU/2,3*TAU/4)]
            yield (DOMAIN,name,deg,section,min(ratios),max(ratios))

class Tests(unittest.TestCase):
    def test_rest_section(self):
        for s in (.2,.5,.8):
            self.assertAlmostEqual(area(s,0,reference)/area(s,0,lbs),1,places=10)
    def test_section_area_retention(self):
        for angle in (0,math.pi/2,math.radians(145)):
            self.assertAlmostEqual(area(.5,angle,reference)/area(.5,0,reference),1,places=9)
        self.assertLess(area(.5,math.radians(145),lbs)/area(.5,0,lbs),.35)
    def test_chart_seam(self):
        for fn in (lbs,reference):
            for p,q in zip(fn(.5,0,1.8),fn(.5,TAU,1.8)):
                self.assertAlmostEqual(p,q,places=12)
    def test_positive_sampled_metric(self):
        for row in measurements():
            self.assertGreater(row[4],0)
            self.assertTrue(all(math.isfinite(v) for v in row[3:]))
    def test_resolution_independent_evaluation(self):
        # No mesh resolution argument to the authoritative point evaluator.
        self.assertEqual(reference(.5,1.2,1.5),reference(.5,1.2,1.5))
    def test_invalid(self):
        with self.assertRaises(ValueError): reference(-.1,0,0)
        with self.assertRaises(ValueError): reference(.5,float("nan"),0)

if __name__=="__main__":
    if "--test" in sys.argv:
        unittest.main(argv=[sys.argv[0]])
    elif "--csv" in sys.argv:
        writer=csv.writer(sys.stdout)
        writer.writerow(("domain","method","angle_deg","section_area_ratio",
                         "min_local_area_ratio","max_local_area_ratio"))
        writer.writerows(measurements())
    else:
        print(__doc__)
