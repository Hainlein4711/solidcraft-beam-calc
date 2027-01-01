# Structural Beam & Stability Calc (`beam-calc`)

[![CI](https://github.com/Hainlein4711/solidcraft-beam-calc/actions/workflows/release.yml/badge.svg)](https://github.com/Hainlein4711/solidcraft-beam-calc/actions/workflows/release.yml)

Analytical structural calculation and stability plugin for [SolidCraft](https://github.com/Hainlein/Solidcraft). Requires SolidCraft 0.79.0 or newer. Computes bending stress, deflection, safety factors, center-of-mass tip stability, and equivalent wall thickness while generating parametric structural beams and ribbed gusset brackets.

![Structural Beam & Stability Calc](images/workshop-card.png)

## Demo

![Beam & Stress Analyzer Demo](images/demo.gif)

[Watch Full HD Demo (MP4)](images/demo.mp4)

## Tools

- **Beam Stress & Deflection Sizer** (`beam-sizer`) — Computes second moment of area, section modulus, peak bending stress, tip/midspan deflection, yield safety factor, and mass for `i-beam`, `box-section`, `u-channel`, and `t-beam` profiles under `cantilever` or `simply-supported` loading, and creates the 3D beam solid.
- **Center of Mass & Tip Stability** (`cg-stability`) — Computes volume-weighted 3D center of mass across all bodies in the active design, footprint edge margins, and critical tip-over angle, optionally placing a 3D CG crosshair marker.
- **Ribbed Structural Bracket** (`ribbed-bracket`) — Generates an L-bracket with 1–3 triangular gusset ribs and mounting holes sized for a given tip load and material (`pla`, `petg`, `aluminum-6061`, `steel-s235`).
- **Mass & Equivalent Wall Check** (`wall-mass-check`) — Evaluates volume, surface area, mass, equivalent wall thickness (`2 * V / A`), and bounding-box fill ratio for selected bodies.
- **Edit Last Analysis** (`edit-last`) — Reopens the previous calculation dialog with its saved parameters.


## Works well with

- [Tolerance Stack & ISO Fit Lab](https://workshop.solidcraft.io/plugin/hainlein/tolerance-fit)
- [Brackets](https://workshop.solidcraft.io/plugin/hainlein/brackets)
- [Extrusion Kit](https://workshop.solidcraft.io/plugin/hainlein/extrusion-kit)

## License

Dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE).
