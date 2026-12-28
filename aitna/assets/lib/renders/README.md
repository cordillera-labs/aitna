# Mechanism-suite renders

Stills + animated GIFs of the `aitna/assets/lib/` mechanism sub-assets
(clevis_hinge, rail_slide, piston_ram, ball_socket, double_clevis, u_joint,
two_joint_arm, walker_leg, rail_carriage, cleat_belt, mechanism_chain) and the
neutral rig fixtures. Kept locally for reference/reuse but GITIGNORED — they
regenerate from the committed `.aitna` sources:

    AITNA_SHADED=1 blender -b -P aitna/bpy/render.py -- aitna/assets/lib/<name>.aitna \
        aitna/assets/lib/renders/<name>.png --geo-check intensive --res 512
    blender -b -P aitna/bpy/render.py -- aitna/assets/lib/<name>.aitna \
        aitna/assets/lib/renders/<name>.gif --anim --res 320

Stills render SHADED (EEVEE studio rig) so the PBR metals + any texture channels
(machined roughness, cast/hammered bump) actually read; GIFs stay Workbench —
they carry the motion story and EEVEE per-frame is slow on this VM's software GL.
