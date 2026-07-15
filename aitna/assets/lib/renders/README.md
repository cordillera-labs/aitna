# Mechanism-suite renders

Stills + animated GIFs of the `aitna/assets/lib/` mechanism sub-assets
(clevis_hinge, rail_slide, piston_ram, ball_socket, double_clevis) and the
neutral rig fixtures. Kept locally for reference/reuse but GITIGNORED — they
regenerate from the committed `.aitna` sources:

    blender -b -P aitna/bpy/render.py -- aitna/assets/lib/<name>.aitna \
        aitna/assets/lib/renders/<name>.png --geo-check intensive --res 512
    blender -b -P aitna/bpy/render.py -- aitna/assets/lib/<name>.aitna \
        aitna/assets/lib/renders/<name>.gif --anim --res 320
