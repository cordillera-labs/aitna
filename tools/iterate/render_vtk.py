#!/usr/bin/env python3
"""Render multiple fixed camera views from one GLB import in one VTK process.

Requires VTK; run under xvfb-run when DISPLAY is unavailable on Linux.
Independent of Aitna's parser and Blender implementation.
"""
import argparse
import json
import math
from pathlib import Path
import sys

VIEWS = {
    "iso": (1.5, 0.95, 1.7),
    "front": (0, 0, 1),
    "right": (1, 0, 0),
    "top": (0, 1, 0),
    "back": (0, 0, -1),
    "left": (-1, 0, 0),
    "bottom": (0, -1, 0),
}


def render(glb: Path, output: Path, views: list[str], size: int) -> dict:
    try:
        import vtk
    except ImportError as exc:
        raise RuntimeError("VTK is not installed; install python package vtk") from exc

    window = vtk.vtkRenderWindow()
    window.SetOffScreenRendering(1)
    window.SetSize(size, size)
    window.SetMultiSamples(4)
    renderer = vtk.vtkRenderer()
    window.AddRenderer(renderer)
    importer = vtk.vtkGLTFImporter()
    importer.SetFileName(str(glb.resolve()))
    importer.SetRenderWindow(window)
    importer.Update()
    renderer = importer.GetRenderer() or renderer
    renderer.SetBackground(0.035, 0.055, 0.080)
    renderer.SetBackground2(0.17, 0.21, 0.28)
    renderer.GradientBackgroundOn()

    actors = renderer.GetActors()
    actors.InitTraversal()
    count = 0
    while (actor := actors.GetNextActor()) is not None:
        if not actor.GetVisibility():
            continue
        count += 1
        prop = actor.GetProperty()
        # VTK imports glTF rasters as PBR textures on the actor's property.
        # Forcing Phong for EVERY actor silently drops those texture maps and
        # renders textured parts white. Preserve PBR on textured materials;
        # use a modest nonmetallic preview without an environment cubemap.
        if prop.GetNumberOfTextures() > 0:
            prop.SetInterpolationToPBR()
            prop.SetMetallic(0.0)
            prop.SetRoughness(0.80)
        else:
            prop.SetInterpolationToPhong()
            prop.SetAmbient(0.23)
            prop.SetDiffuse(0.83)
            prop.SetSpecular(0.30)
            prop.SetSpecularPower(32)
    if count < 1:
        raise ValueError("GLB importer produced no visible actors")

    b = renderer.ComputeVisiblePropBounds()
    if not all(math.isfinite(x) for x in b):
        raise ValueError(f"invalid model bounds: {b}")
    center = [(b[2*i] + b[2*i+1])/2 for i in range(3)]
    spans = [b[2*i+1] - b[2*i] for i in range(3)]
    if max(spans) <= 0:
        raise ValueError("model geometry has zero-sized bounds")
    # Camera framing based on the model, not an individual view. This is
    # intentionally identical for the four canonical views.
    distance = max(spans) * 2.7
    scale = max(spans) * 0.76
    camera = renderer.GetActiveCamera()
    camera.ParallelProjectionOn()
    camera.SetParallelScale(scale)
    camera.SetFocalPoint(*center)

    renderer.AutomaticLightCreationOff()
    for direction, intensity in [((1.6,2.4,1.8),1.25), ((-1.8,0.7,-1.0),0.50), ((-1.1,2.0,2.1),0.38)]:
        light=vtk.vtkLight()
        light.SetLightTypeToSceneLight()
        light.SetPosition(*(center[i] + direction[i]*distance for i in range(3)))
        light.SetFocalPoint(*center)
        light.SetIntensity(intensity)
        renderer.AddLight(light)

    output.mkdir(parents=True, exist_ok=True)
    for view in views:
        direction = VIEWS[view]
        mag = math.sqrt(sum(v*v for v in direction))
        camera.SetPosition(*(center[i] + (direction[i]/mag)*distance for i in range(3)))
        if view in ("top", "bottom"):
            camera.SetViewUp(0, 0, -1 if view == "top" else 1)
        else:
            camera.SetViewUp(0, 1, 0)
        camera.OrthogonalizeViewUp()
        renderer.ResetCameraClippingRange()
        window.Render()
        capture=vtk.vtkWindowToImageFilter()
        capture.SetInput(window)
        capture.SetInputBufferTypeToRGBA()
        capture.ReadFrontBufferOff()
        capture.Update()
        writer=vtk.vtkPNGWriter()
        writer.SetFileName(str(output / f"{view}.png"))
        writer.SetInputConnection(capture.GetOutputPort())
        writer.Write()
        if not (output / f"{view}.png").stat().st_size:
            raise RuntimeError(f"empty PNG for {view}")
    return {"actors":count, "bounds":[round(x,6) for x in b],"views":views,"size":size}


def main(argv=None):
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("glb",type=Path)
    parser.add_argument("output",type=Path)
    parser.add_argument("--views",default="iso,front,right,top")
    parser.add_argument("--size",type=int,default=512)
    args=parser.parse_args(argv)
    views=[x.strip() for x in args.views.split(",") if x.strip()]
    if not views or any(x not in VIEWS for x in views):
        parser.error("unsupported view name; choose from: " + ", ".join(VIEWS))
    if len(views)!=len(set(views)):
        parser.error("duplicate views")
    if args.size<128 or args.size>4096:
        parser.error("size must be 128..4096")
    print(json.dumps(render(args.glb,args.output,views,args.size)))


if __name__ == "__main__":
    main()
