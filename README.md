# Structural Beam & Stability Calc (`beam-calc`)

[![CI](https://github.com/Hainlein4711/solidcraft-beam-calc/actions/workflows/release.yml/badge.svg)](https://github.com/Hainlein4711/solidcraft-beam-calc/actions/workflows/release.yml)

Analytical structural calculation and stability plugin for [SolidCraft](https://github.com/Hainlein/Solidcraft). Requires SolidCraft 0.80.0 or newer. Computes bending stress, deflection, safety factors, center-of-mass tip stability, and equivalent wall thickness while generating parametric structural beams and ribbed gusset brackets.

![Structural Beam & Stability Calc](images/workshop-card.png)

## Demo

![Beam & Stress Analyzer Demo](images/demo.gif)

[Watch Full HD Demo (MP4)](images/demo.mp4)

## Tools

- **Beam Stress & Deflection Sizer** (`beam-sizer`) — Computes second moment of area, section modulus, peak bending stress, tip/midspan deflection, yield safety factor, and mass for `i-beam`, `box-section`, `u-channel`, and `t-beam` profiles under `cantilever` or `simply-supported` loading, and creates the 3D beam solid. An optional stress diagram shows where the beam is loaded most.
- **Center of Mass & Tip Stability** (`cg-stability`) — Computes volume-weighted 3D center of mass across all bodies in the active design, footprint edge margins, and critical tip-over angle, optionally placing a 3D CG crosshair marker.
- **Ribbed Structural Bracket** (`ribbed-bracket`) — Generates an L-bracket with 1–3 triangular gusset ribs and mounting holes clear of them, sized for a given tip load and material (`pla`, `petg`, `aluminum-6061`, `steel-s235`).
- **Mass & Equivalent Wall Check** (`wall-mass-check`) — Evaluates volume, surface area, mass, equivalent wall thickness (`2 * V / A`), and bounding-box fill ratio for selected bodies.
- **Edit Last Analysis** (`edit-last`) — Reopens the previous calculation dialog with its saved parameters.
- **Replace Last Analysis** (`replace-last`) — Takes back the last part and reopens its dialog, so the changed part takes its place.


## Stress diagram

**Add a stress diagram** in **Beam Stress & Deflection Sizer** places a second body, *Stress Diagram*, in front of the beam. Its 11 bars show the highest bending stress in each part of the span. The highest bar is as high as the beam.

| Colour | Share of the yield strength |
| --- | --- |
| Green | up to 50 % |
| Yellow | up to 80 % |
| Orange | up to 100 % |
| Red | above 100 % |

- A cantilever is fixed at its left end (lowest X) and loaded at the other end. A simply supported beam is loaded at midspan.
- The values come from the same beam formula as the dialog. This is not a finite element analysis: self-weight, shear, holes and notches are not included.
- The diagram is a normal body. Delete it before you check the center of mass or export the design. It does not follow later changes.

## Replace the last part

**Edit Last Analysis** makes another part and leaves the first one in the design. **Replace Last Analysis** takes the first one back and then opens the dialog with its values.

- It works only directly after the part was made. If you changed anything in the design since, or closed and reopened it, nothing is taken back and the command says so.
- The part is gone while the dialog is open. If you cancel, Redo in SolidCraft brings it back.

## Works well with

- [Tolerance Stack & ISO Fit Lab](https://workshop.solidcraft.io/plugin/hainlein/tolerance-fit)
- [Brackets](https://workshop.solidcraft.io/plugin/hainlein/brackets)
- [Extrusion Kit](https://workshop.solidcraft.io/plugin/hainlein/extrusion-kit)

## License

Dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE).
