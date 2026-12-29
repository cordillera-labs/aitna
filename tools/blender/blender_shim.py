"""A `blender` command over the PyPI `bpy` module, for a machine with no Blender.

`install.sh` puts this file on the PATH as `blender`. The repo's suites and
`aitna/bpy/transpile.py` call `blender --background --python FILE -- ARGS`; the
shim accepts exactly that command line and runs FILE as `__main__`. It refuses
an argument it does not know, so a caller never gets a silently different run.
"""
import runpy
import sys

import bpy

args = sys.argv[1:]
own = args[:args.index("--")] if "--" in args else args
if "--version" in own or "-v" in own:
    print("Blender", bpy.app.version_string)
    sys.exit(0)

script = None
it = iter(own)
for a in it:
    if a in ("-P", "--python"):
        script = next(it, None)
    elif a not in ("-b", "--background", "--factory-startup"):
        sys.exit(f"blender shim: unsupported argument {a!r}")
if script is None:
    sys.exit("blender shim: no --python FILE; only background script runs work")

if "--factory-startup" in own:
    bpy.ops.wm.read_factory_settings()
sys.argv = ["blender"] + args       # Blender gives a script its full command line
del sys.path[0]                     # the shim's own directory
runpy.run_path(script, run_name="__main__")
