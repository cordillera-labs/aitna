#!/usr/bin/env python3
"""Q4 research: continuous pose-activated rest-chart elbow bulge and crease.

No language/IR change. GLB morph vertices are a lowering, not canonical data.
Run: python3 tools/research/pose_chart_corrective.py --test
     python3 tools/research/pose_chart_corrective.py --csv
"""
import argparse
import math
import unittest

DOMAIN = "arm.elbow.rest"
TAU = 2 * math.pi

def smoothstep(t):
    t = max(0.0, min(1.0, t))
    return t*t*(3.0-2.0*t)

def activation(angle):
    if not math.isfinite(angle):
        raise ValueError("nonfinite joint angle")
    return smoothstep((angle-math.radians(25))/math.radians(95))

def periodic_delta(a,b):
    if not (math.isfinite(a) and math.isfinite(b)):
        raise ValueError("nonfinite chart angle")
    return (a-b+math.pi)%TAU-math.pi

def bump(s,theta,sc,tc,along,around):
    """Compact C1 support on named stable rest chart; angles are radians."""
    if not math.isfinite(s) or not 0 <= s <= 1:
        raise ValueError("invalid rest coordinate")
    x=(s-sc)/along
    y=periodic_delta(theta,tc)/around
    r=math.hypot(x,y)
    return (1-smoothstep(r)) if r < 1 else 0.0

def rest_height(s,theta):
    return 0.0

def corrective_height(s,theta):
    # Anterior bicep swell and posterior elbow crease; signed metres.
    return (0.022*bump(s,theta,.48,0.0,.22,.9)
            -0.009*bump(s,theta,.52,math.pi,.11,.48))

def posed_height(s,theta,angle):
    return rest_height(s,theta)+activation(angle)*corrective_height(s,theta)

def morph_delta(s,theta):
    """Rest-domain normal displacement, independent of pose and tessellation."""
    return corrective_height(s,theta)

def area_metric(s,theta,angle,eps=1e-4):
    """Local normal graph on cylindrical rest reference, finite-difference area."""
    radius=0.065
    def point(u,v):
        r=radius+posed_height(u,v,angle)
        return (0.5*u,r*math.cos(v),r*math.sin(v))
    lo,hi=max(0,s-eps),min(1,s+eps)
    p0,p1=point(lo,theta),point(hi,theta)
    q0,q1=point(s,theta-eps),point(s,theta+eps)
    du=[(b-a)/(hi-lo) for a,b in zip(p0,p1)]
    dv=[(b-a)/(2*eps) for a,b in zip(q0,q1)]
    cross=(du[1]*dv[2]-du[2]*dv[1],du[2]*dv[0]-du[0]*dv[2],
           du[0]*dv[1]-du[1]*dv[0])
    return math.sqrt(sum(x*x for x in cross))

def diagnostics(samples=40):
    lo=float("inf");hi=0.0
    for i in range(1,samples):
        for j in range(samples):
            s=i/samples;theta=TAU*j/samples
            ratio=area_metric(s,theta,math.radians(120))/area_metric(s,theta,0)
            lo=min(lo,ratio);hi=max(hi,ratio)
    return lo,hi

class CorrectiveTests(unittest.TestCase):
    def test_neutral(self):
        for s in (.2,.48,.52,.8):
            self.assertEqual(posed_height(s,0,0),0)
    def test_activation(self):
        self.assertEqual(activation(0),0)
        self.assertEqual(activation(math.radians(120)),1)
        self.assertGreater(activation(math.radians(70)),0)
        self.assertLess(activation(math.radians(70)),1)
    def test_signed_sculpt(self):
        self.assertGreater(morph_delta(.48,0),.02)
        self.assertLess(morph_delta(.52,math.pi),-.008)
    def test_periodic(self):
        for s in (.2,.48,.52,.8):
            self.assertAlmostEqual(morph_delta(s,0),morph_delta(s,TAU),places=12)
    def test_continuous_driver(self):
        x=math.radians(25)
        self.assertLess(abs(activation(x+1e-5)-activation(x)),1e-8)
        self.assertLess(abs(activation(math.radians(120)+1e-5)-activation(math.radians(120))),1e-8)
    def test_area(self):
        low,high=diagnostics(24)
        self.assertGreater(low,.2)
        self.assertLess(high,2.5)
    def test_invalid(self):
        for s in (-.1,1.1,float("nan")):
            with self.assertRaises(ValueError):
                morph_delta(s,0)
        with self.assertRaises(ValueError):
            activation(float("nan"))

if __name__=="__main__":
    p=argparse.ArgumentParser()
    p.add_argument("--test",action="store_true")
    p.add_argument("--csv",action="store_true")
    a=p.parse_args()
    if a.test:
        unittest.main(argv=["pose_chart_corrective.py"])
    elif a.csv:
        print("domain,min_area_ratio,max_area_ratio")
        print("%s,%.8f,%.8f"%(DOMAIN,*diagnostics()))
    else:
        p.print_help()
