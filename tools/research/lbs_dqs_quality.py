#!/usr/bin/env python3
"""Q6: continuous rest-chart two-joint LBS vs restricted DQS reference.

Run: python3 tools/research/lbs_dqs_quality.py --test
     python3 tools/research/lbs_dqs_quality.py --csv
This is a hinge-only quality experiment, not a production DQS implementation.
"""
import csv
import math
import sys
import unittest

DOMAIN = "arm.elbow.rest"
TAU = 2 * math.pi

def smoothstep(t):
    t = min(1., max(0., t))
    return t*t*(3.-2.*t)

def weight(s):
    if not math.isfinite(s) or not 0 <= s <= 1:
        raise ValueError("invalid rest-chart arc coordinate")
    return smoothstep((s-.3)/.4)

def point(s, theta):
    if not math.isfinite(theta):
        raise ValueError("invalid chart angle")
    radius = .16*(1.-.35*s)
    return (radius*math.cos(theta), radius*.72*math.sin(theta), s-.5)

def rotate_y(p, angle):
    x,y,z = p
    c,sn = math.cos(angle),math.sin(angle)
    return (c*x+sn*z,y,-sn*x+c*z)

def blend(s,theta,angle,method):
    p=point(s,theta)
    w=weight(s)
    if method=="lbs":
        q=rotate_y(p,angle)
        return tuple((1.-w)*a+w*b for a,b in zip(p,q))
    if method=="dqs":
        # Exact restricted case: two rigid rotations about the SAME Y hinge,
        # zero translation. Normalized quaternion blend; not general DQS.
        h=angle/2.
        scalar=(1.-w)+w*math.cos(h)
        y=w*math.sin(h)
        if math.hypot(scalar,y)<1e-12:
            raise ValueError("ambiguous antipodal quaternion blend")
        return rotate_y(p,2.*math.atan2(y,scalar))
    raise ValueError("unknown method")

def cross(a,b):
    return (a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0])

def subtract(a,b):
    return tuple(x-y for x,y in zip(a,b))

def norm(a):
    return math.sqrt(sum(x*x for x in a))

def section_metrics(s,angle,method,samples=256):
    # Sampling is for diagnostics only, never canonical geometry.
    pts=[blend(s,TAU*i/samples,angle,method) for i in range(samples)]
    area=[0.,0.,0.]
    for i in range(samples):
        c=cross(pts[i],pts[(i+1)%samples])
        for j in range(3):
            area[j]+=c[j]/2.
    return norm(area)

def local_metric(s,theta,angle,method,eps=1e-5):
    f=lambda u,v: blend(u,v,angle,method)
    ds=tuple(x/(2*eps) for x in subtract(f(s+eps,theta),f(s-eps,theta)))
    dt=tuple(x/(2*eps) for x in subtract(f(s,theta+eps),f(s,theta-eps)))
    return norm(cross(ds,dt))

def demo():
    for degrees in (0,60,90,120,145):
        for method in ("lbs","dqs"):
            angle=math.radians(degrees)
            area=section_metrics(.5,angle,method)
            rest=section_metrics(.5,0,method)
            ratios=[local_metric(s,t,angle,method)/local_metric(s,t,0,method)
                    for s in (.35,.45,.5,.55,.65)
                    for t in (0,TAU/4,TAU/2,3*TAU/4)]
            yield (DOMAIN,method,degrees,area/rest,min(ratios),max(ratios))

class Tests(unittest.TestCase):
    def test_partition_and_c1(self):
        self.assertEqual(weight(.3),0.)
        self.assertEqual(weight(.7),1.)
        self.assertAlmostEqual(weight(.3+1e-5),weight(.3),places=8)
        self.assertAlmostEqual(weight(.7-1e-5),weight(.7),places=8)

    def test_seam(self):
        for method in ("lbs","dqs"):
            for angle in (0,math.pi*.8):
                for p,q in zip(blend(.5,0,angle,method),blend(.5,TAU,angle,method)):
                    self.assertAlmostEqual(p,q,places=12)

    def test_rest_and_endpoints(self):
        for method in ("lbs","dqs"):
            for s in (0,.2,.5,.8,1):
                self.assertEqual(blend(s,0,0,method),point(s,0))
            self.assertEqual(blend(.2,0,1,method),point(.2,0))
            for x,y in zip(blend(.8,0,1,method),rotate_y(point(.8,0),1)):
                self.assertAlmostEqual(x,y,places=12)

    def test_midsection_dqs_preserves_area(self):
        angle=math.radians(145)
        rest=section_metrics(.5,0,"lbs")
        self.assertLess(section_metrics(.5,angle,"lbs")/rest,.35)
        self.assertAlmostEqual(section_metrics(.5,angle,"dqs")/rest,1,places=10)

    def test_finite_local_metrics(self):
        for row in demo():
            self.assertTrue(all(math.isfinite(x) for x in row[3:]))
            self.assertGreater(row[4],0)

    def test_invalid(self):
        with self.assertRaises(ValueError):
            weight(-.1)
        with self.assertRaises(ValueError):
            blend(.5,0,0,"invalid")
        with self.assertRaises(ValueError):
            point(.5,float("nan"))

if __name__=="__main__":
    if "--test" in sys.argv:
        unittest.main(argv=[sys.argv[0]])
    elif "--csv" in sys.argv:
        writer=csv.writer(sys.stdout)
        writer.writerow(("domain","method","angle_deg","section_area_ratio",
                         "min_local_area_ratio","max_local_area_ratio"))
        writer.writerows(demo())
    else:
        print(__doc__)
