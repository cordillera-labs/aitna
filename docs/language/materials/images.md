---
title: Images
summary: A picture file (PNG, JPEG) as a colour, a roughness or a label, from a path or inside the source.
heads:
also: image texture, texture map, bitmap, photo, PNG, JPG, logo, UV map, roughness map, PBR texture set, data URI, base64, pixel art, magenta checker
---
# Images

`texture(image: "…")` reads a picture. The text is a path beside the `.aitna` file, or the picture
itself as a data URI, so that one file holds all.

```aitna
let heart: String = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAgAAAAIAQMAAAD+wSzIAAAABlBMVEXw6NLEHihTXvRjAAAAFklEQVR42mNgYEhj+A+EdQw2DBIMDAAeEAM3tuxY9wAAAABJRU5ErkJggg=="

badge_box = shape {
  part body = cube((0.2, 0.2, 0.2)) |> bevel(0.006)
  finish body with: texture(image: heart, filter: nearest)
}
```

![A cream cube with a red heart of large pixels on each face](../images/materials-images.webp)

## The arguments

| argument | meaning |
|---|---|
| `image:` | `"textures/rust.png"`, a data URI, or the name of a `String` |
| `scale:` or `pitch:` | the number of repeats, or the size of one repeat in metres |
| `filter:` | `linear` (smooth, the default) or `nearest` (sharp pixels, as here) |
| `decode:` | `srgb` for a colour picture, `linear` for data. Aitna finds it from the use of the image |

## Rules

- A colour picture goes to `base_colour:` or directly to `with:`. A grey picture goes to `roughness:`,
  `metallic:` or `normal:`, where it is a height and not a purple normal map.
- PNG and JPEG work. SVG does not: a picture is pixels.
- Each side of the part gets the whole picture, as if a lamp projects it from that side. For one face, use
  that face as the target of the [`finish`](finish.md). For one place on a face, use a decal.
- One image for a colour and for a number is `E-DECODE`. Write the `texture(…)` two times, with
  `decode: srgb` and `decode: linear`.
- A PNG with a clear background keeps its shape as a [decal](decals.md). That is the way to put a
  logo or a text on a part.
- The base64 text is one line. It cannot have a line break.
- An image that is missing stops the export, and the message names it. With `--force` a magenta and
  black checker shows in its place.

## Mistakes

```aitna wrong
finish body with: material(base_colour: "wood.png")                              # E-SORT: write `texture(image: "wood.png")`
finish body with: texture(image: heart, filter: sharp)                           # E-ARG: the words are `linear` and `nearest`
finish body with: texture(image: heart) uv: triplanar                            # W-UV-TRIPLANAR: a GLB cannot blend the sides; leave `uv:` out
finish body with: texture(pattern: noise, image: heart)                          # E-ARG: one source, not two
```
