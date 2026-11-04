#!/usr/bin/env python3
"""Q5: regularized fitting of a continuous rest-chart corrective to posed samples.
Run: python3 tools/research/posed_field_fit.py --test
     python3 tools/research/posed_field_fit.py --csv
No vertex-indexed canonical data, syntax, or IR changes.
"""
import math
import unittest
import sys
DOMAIN="arm.elbow.rest"
CENTERS=((.38,-.3),(.50,0.),(.62,.3))
TAU=2*math.pi

def kernel(s,t,center):
    if not (math.isfinite(s) and math.isfinite(t) and 0<=s<=1):
        raise ValueError("invalid chart coordinate")
    dt=(t-center[1]+math.pi)%TAU-math.pi
    d=math.hypot((s-center[0])/.19,dt/.72)
    return (1-d*d)**2 if d<1 else 0.

def basis(s,t):
    return tuple(kernel(s,t,c) for c in CENTERS)

def field(s,t,coeff):
    return sum(a*b for a,b in zip(basis(s,t),coeff))

def posed_gain(s,angle):
    if not math.isfinite(angle):raise ValueError("invalid angle")
    w=.5+.18*math.sin(math.pi*s)
    return (1-w)+w*math.cos(angle)

def solve(matrix,rhs):
    n=len(rhs); a=[list(row)+[rhs[i]] for i,row in enumerate(matrix)]; pivots=[]
    for j in range(n):
        k=max(range(j,n),key=lambda i:abs(a[i][j]))
        if abs(a[k][j])<1e-14:raise ValueError("singular system")
        a[j],a[k]=a[k],a[j]; pivot=a[j][j]; pivots.append(abs(pivot))
        for col in range(j,n+1):a[j][col]/=pivot
        for i in range(n):
            if i==j:continue
            v=a[i][j]
            for col in range(j,n+1):a[i][col]-=v*a[j][col]
    return tuple(row[-1] for row in a),max(pivots)/min(pivots)

def fit(observations,angle,regularization=.001):
    if not math.isfinite(regularization) or regularization<=0:
        raise ValueError("positive regularization required")
    n=len(CENTERS)
    gram=[[regularization if i==j else 0. for j in range(n)] for i in range(n)]
    rhs=[0.]*n; rows=[]
    for s,t,desired in observations:
        if not math.isfinite(desired):raise ValueError("invalid observation")
        row=[posed_gain(s,angle)*x for x in basis(s,t)]
        rows.append((row,desired))
        for i in range(n):
            rhs[i]+=row[i]*desired
            for j in range(n):gram[i][j]+=row[i]*row[j]
    if not rows:raise ValueError("empty observations")
    coeff,proxy=solve(gram,rhs)
    rms=math.sqrt(sum((sum(x*y for x,y in zip(row,coeff))-target)**2
                      for row,target in rows)/len(rows))
    return coeff,rms,proxy

def demo():
    original=(.014,.025,-.009)
    for degrees in (65,120,145):
        a=math.radians(degrees)
        obs=[(i/30.,-1+j/12.,posed_gain(i/30.,a)*field(i/30.,-1+j/12.,original))
             for i in range(5,26) for j in range(25)]
        yield degrees,*fit(obs,a)

class Tests(unittest.TestCase):
    def test_seam(self):
        self.assertAlmostEqual(field(.5,0,(1,2,3)),field(.5,TAU,(1,2,3)),places=12)
    def test_recovery(self):
        original=(.014,.025,-.009);a=math.radians(65)
        obs=[(i/30.,j/20.,posed_gain(i/30.,a)*field(i/30.,j/20.,original))
             for i in range(8,23) for j in range(-10,11)]
        coeff,rms,proxy=fit(obs,a,1e-7)
        self.assertLess(max(abs(x-y) for x,y in zip(coeff,original)),1e-5)
        self.assertLess(rms,1e-6)
        self.assertGreaterEqual(proxy,1)
    def test_degenerate_pose_regularized(self):
        c,r,p=fit([(.5,0,.01),(.5,.1,.01)],math.pi,.01)
        self.assertTrue(all(math.isfinite(x) for x in (*c,r,p)))
    def test_invalid(self):
        with self.assertRaises(ValueError):fit([],0)
        with self.assertRaises(ValueError):fit([(.5,0,1)],0,0)
        with self.assertRaises(ValueError):fit([(.5,0,float("nan"))],0)
        with self.assertRaises(ValueError):fit([(1.5,0,1)],0)

if __name__=="__main__":
    if "--test" in sys.argv:unittest.main(argv=[sys.argv[0]])
    elif "--csv" in sys.argv:
        print("domain,pose_deg,coefficients_m,posed_rms_m,pivot_ratio_proxy")
        for a,c,r,p in demo():print(f"{DOMAIN},{a},{'|'.join(map(str,c))},{r:.9g},{p:.6g}")
