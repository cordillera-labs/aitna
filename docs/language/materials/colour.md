---
title: Colour
summary: A colour is three linear numbers from 0 to 1, so a value from a colour picker must be converted first.
heads:
also: rgb, hex, sRGB, linear, gamma, colour picker, washed out, too bright, color, palette
---
# Colour

A colour is a tuple `(red, green, blue)`, each number from 0 to 1. The numbers are **linear**: they
measure light. A colour picker and a hex code give screen values (sRGB), which are larger. A screen
value that you copy without a conversion looks pale.

```aitna
fn paint(colour: Vec3): Material = material(base_colour: colour, roughness: 0.4)

colour_chips = shape {
  part chips = linear(count: 4, offset: (0.11, 0, 0)) of { cube((0.1, 0.1, 0.02)) |> bevel(0.002) }
  finish chips with: [
    paint((0.78, 0.35, 0.16)),        # the hex code #C85A28, copied with no conversion: too pale
    paint((0.578, 0.102, 0.021)),     # #C85A28, converted
    paint((0.5, 0.5, 0.5)),           # looks like a light grey, not like a middle grey
    paint((0.216, 0.216, 0.216))]     # the middle grey of a screen, #808080
}
```

![Four chips from left to right: a pale orange, a strong orange, a light grey, a middle grey](../images/materials-colour.webp)

## Convert a screen value

For a screen value `s` from 0 to 1 (a hex pair divided by 255), the linear value is about `s` to the
power 2.2. This table is exact to three digits:

| screen, 0 to 255 | 0 | 32 | 64 | 96 | 128 | 160 | 192 | 224 | 255 |
|---|---|---|---|---|---|---|---|---|---|
| hex | 00 | 20 | 40 | 60 | 80 | A0 | C0 | E0 | FF |
| linear | 0 | 0.014 | 0.051 | 0.117 | 0.216 | 0.352 | 0.527 | 0.745 | 1 |

## Values to start from

| look | linear colour |
|---|---|
| white paint · black rubber | `(0.75, 0.75, 0.72)` · `(0.02, 0.02, 0.022)` |
| signal red · hazard yellow · amber yellow | `(0.45, 0.02, 0.015)` · `(0.85, 0.6, 0.01)` · `(0.8, 0.42, 0.01)` |
| navy · forest green | `(0.01, 0.025, 0.1)` · `(0.02, 0.09, 0.03)` |
| steel · aluminium (`metallic: 1`) | `(0.56, 0.57, 0.58)` · `(0.91, 0.92, 0.92)` |
| gold · copper · brass (`metallic: 1`) | `(1, 0.77, 0.34)` · `(0.95, 0.64, 0.54)` · `(0.7, 0.45, 0.14)` |

## Rules

- A `let` gives a colour a name: `let ink: Vec3 = (0.01, 0.025, 0.1)`.
- Colour arithmetic is linear too. `0.5 * ink` is half the light.
- An image file needs no conversion: see [Images](images.md).

## Mistakes

```aitna wrong
finish chips with: material(base_colour: (200, 90, 40))        # W-RANGE: divide by 255, then convert
finish chips with: material(base_colour: "#C85A28")            # E-SORT: there is no hex colour; write three numbers
```
