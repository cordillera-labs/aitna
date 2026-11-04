#!/usr/bin/env python3
"""Q5: 3D weighted-LBS corrective fit on a stable named rest chart.

Run: python3 tools/research/posed_vector_fit.py --test
     python3 tools/research/posed_vector_fit.py --csv
Samples are solver measurements, never canonical vertex displacements.
"""
import math
import unittest
from posed_field_fit import basis, solve, TAU

DOMAIN = "arm.elbow.rest"

def matvec(a, x):
    return tuple(sum(a[i][j]*x[j] for j in range(3)) for i in range(3))

def skin_matrix(s, angle):
    if not (0 <= s <= 1 and math.isfinite(angle)):
        raise ValueError("invalid rest chart or pose")
    w = .5 + .18*math.sin(math.pi*s)
    c, sn = math.cos(angle), math.sin(angle)
    # LBS: identity and an elbow rotation about the chart's Y axis.
    return ((1-w+w*c, 0., w*sn),
            (0., 1., 0.),
            (-w*sn, 0., 1-w+w*c))

def field(s, t, coeff):
    p = basis(s,t)
    return tuple(sum(p[k]*coeff[3*k+i] for k in range(len(p))) for i in range(3))

def fit(observations, angle, regularization=1e-5):
    if not (math.isfinite(regularization) and regularization > 0):
        raise ValueError("positive regularization required")
    n=9
    gram=[[regularization if i==j else 0. for j in range(n)] for i in range(n)]
    rhs=[0.]*n
    rows=[]
    for s,t,target in observations:
        if len(target)!=3 or not all(math.isfinite(v) for v in target):
            raise ValueError("invalid target")
        p=basis(s,t)
        a=skin_matrix(s,angle)
        for axis in range(3):
            row=[p[k]*a[axis][i] for k in range(3) for i in range(3)]
            rows.append((row,target[axis]))
            for i in range(n):
                rhs[i]+=row[i]*target[axis]
                for j in range(n):
                    gram[i][j]+=row[i]*row[j]
    if not rows:
        raise ValueError("empty observations")
    coeff,pivot_proxy=solve(gram,rhs)
    rms=math.sqrt(sum((sum(row[i]*coeff[i] for i in range(n))-y)**2
                      for row,y in rows)/len(rows))
    return coeff,rms,pivot_proxy

def demo():
    original=(.014,0.,.002, .025,.003,0., -.009,0.,.004)
    for degrees in (65,120,145,180):
        angle=math.radians(degrees)
        obs=[]
        for i in range(7,24):
            for j in range(-12,13):
                s,t=i/30.,j/12.
                obs.append((s,t,matvec(skin_matrix(s,angle),field(s,t,original))))
        coeff,rms,proxy=fit(obs,angle)
        yield degrees,rms,proxy,max(abs(a-b) for a,b in zip(coeff,original))

class Tests(unittest.TestCase):
    def test_recover_vector(self):
        original=(.014,0.,.002,.025,.003,0.,-.009,0.,.004)
        angle=math.radians(90)
        obs=[(i/30.,j/12.,matvec(skin_matrix(i/30.,angle),
              field(i/30.,j/12.,original)))
             for i in range(7,24) for j in range(-12,13)]
        coeff,rms,_=fit(obs,angle,1e-8)
        self.assertLess(rms,1e-6)
        self.assertLess(max(abs(a-b) for a,b in zip(coeff,original)),1e-4)
    def test_seam(self):
        self.assertEqual(field(.5,0,(1,)*9),field(.5,TAU,(1,)*9))
    def test_singular_lbs_regularizes(self):
        a=skin_matrix(.5,math.pi)
        self.assertAlmostEqual(a[0][0],0.,places=12)
        c,r,p=fit([(.5,0,(.01,0,0)),(.5,.1,(.01,0,0))],math.pi)
        self.assertTrue(all(math.isfinite(x) for x in (*c,r,p)))
    def test_invalid(self):
        with self.assertRaises(ValueError):fit([],0)
        with self.assertRaises(ValueError):fit([(.5,0,(0,0,float("nan")))],0)
        with self.assertRaises(ValueError):fit([(.5,0,(0,0,0))],0,0)

if __name__=="__main__":
    import sys
    if "--test" in sys.argv:
        unittest.main(argv=[sys.argv[0]])
    elif "--csv" in sys.argv:
        print("domain,pose_deg,posed_rms_m,pivot_ratio_proxy,max_coefficient_error_m")
        for a,r,p,e in demo():
            print(f"{DOMAIN},{a},{r:.9g},{p:.9g},{e:.9g}")
