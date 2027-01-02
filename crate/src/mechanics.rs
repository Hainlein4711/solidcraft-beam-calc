use serde_json::{Value, json};

use crate::common::{
    NO_BODY, OVERRUN, PlanError, SKETCH_CREATE, Step, block_step, choice, cylinder_step, field,
    integer, number, round,
};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MaterialProps {
    pub e_mpa: f64,
    pub yield_mpa: f64,
    pub density_g_cm3: f64,
}

pub fn material_props(name: &str) -> MaterialProps {
    match name {
        "pla" => MaterialProps {
            e_mpa: 3200.0,
            yield_mpa: 45.0,
            density_g_cm3: 1.24,
        },
        "petg" => MaterialProps {
            e_mpa: 2100.0,
            yield_mpa: 40.0,
            density_g_cm3: 1.27,
        },
        "steel-s235" => MaterialProps {
            e_mpa: 210_000.0,
            yield_mpa: 235.0,
            density_g_cm3: 7.85,
        },
        "oak" => MaterialProps {
            e_mpa: 11_000.0,
            yield_mpa: 45.0,
            density_g_cm3: 0.72,
        },
        _ => MaterialProps {
            e_mpa: 69_000.0,
            yield_mpa: 240.0,
            density_g_cm3: 2.70,
        },
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct BeamRequest {
    pub span_mm: f64,
    pub load_n: f64,
    pub support_type: String,
    pub profile: String,
    pub material: String,
    pub width_mm: f64,
    pub height_mm: f64,
    pub wall_mm: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BeamAnalysis {
    pub area_mm2: f64,
    pub inertia_mm4: f64,
    pub section_modulus_mm3: f64,
    pub max_moment_nmm: f64,
    pub max_stress_mpa: f64,
    pub yield_stress_mpa: f64,
    pub safety_factor: f64,
    pub deflection_mm: f64,
    pub mass_g: f64,
    pub passes_yield: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BracketRequest {
    pub arm_length_mm: f64,
    pub height_mm: f64,
    pub width_mm: f64,
    pub thickness_mm: f64,
    pub load_n: f64,
    pub material: String,
    pub rib_count: u32,
    pub hole_diameter_mm: f64,
}

pub fn beam_request(params: &Value) -> Result<BeamRequest, PlanError> {
    let span_mm = number(params, "span_mm", 300.0, (50.0, 2000.0))?;
    let load_n = number(params, "load_n", 250.0, (5.0, 50_000.0))?;
    let support_type = choice(
        params,
        "support_type",
        "cantilever",
        &["cantilever", "simply-supported"],
    )?;
    let profile = choice(
        params,
        "profile",
        "i-beam",
        &["i-beam", "box-section", "u-channel", "t-beam"],
    )?;
    let material = choice(
        params,
        "material",
        "aluminum-6061",
        &["pla", "petg", "aluminum-6061", "steel-s235", "oak"],
    )?;
    let width_mm = number(params, "width_mm", 30.0, (10.0, 200.0))?;
    let height_mm = number(params, "height_mm", 40.0, (10.0, 300.0))?;
    let wall_mm = number(params, "wall_mm", 4.0, (1.5, 25.0))?;

    if 2.0 * wall_mm >= width_mm {
        return Err(field(
            "wall_mm",
            "wall thickness exceeds half the section width",
        ));
    }
    if 2.0 * wall_mm >= height_mm {
        return Err(field(
            "wall_mm",
            "wall thickness exceeds half the section height",
        ));
    }

    Ok(BeamRequest {
        span_mm,
        load_n,
        support_type,
        profile,
        material,
        width_mm,
        height_mm,
        wall_mm,
    })
}

fn rect_i(b: f64, h: f64) -> f64 {
    b * h * h * h / 12.0
}

pub fn analyze_beam(r: &BeamRequest) -> BeamAnalysis {
    let b = r.width_mm;
    let h = r.height_mm;
    let t = r.wall_mm;

    // Decompose into axis-aligned rectangles (w_i, h_i, y_center_i)
    let rects: Vec<(f64, f64, f64)> = match r.profile.as_str() {
        "box-section" => vec![
            (b, t, t * 0.5),
            (b, t, h - t * 0.5),
            (t, h - 2.0 * t, h * 0.5),
            (t, h - 2.0 * t, h * 0.5),
        ],
        "u-channel" => vec![
            (b, t, t * 0.5),
            (t, h - t, t + (h - t) * 0.5),
            (t, h - t, t + (h - t) * 0.5),
        ],
        "t-beam" => vec![
            (b, t, h - t * 0.5),
            (t, h - t, (h - t) * 0.5),
        ],
        _ => vec![
            // i-beam
            (b, t, t * 0.5),
            (b, t, h - t * 0.5),
            (t, h - 2.0 * t, h * 0.5),
        ],
    };

    let area: f64 = rects.iter().map(|(wi, hi, _)| wi * hi).sum();
    let y_c: f64 = rects.iter().map(|(wi, hi, yi)| wi * hi * yi).sum::<f64>() / area;
    let inertia: f64 = rects
        .iter()
        .map(|(wi, hi, yi)| rect_i(*wi, *hi) + (*wi * *hi) * (*yi - y_c).powi(2))
        .sum();
    let c_max = y_c.max(h - y_c);
    let w_el = inertia / c_max;

    let max_m = if r.support_type == "simply-supported" {
        r.load_n * r.span_mm / 4.0
    } else {
        r.load_n * r.span_mm
    };
    let sigma = max_m / w_el;

    let mat = material_props(&r.material);
    let defl = if r.support_type == "simply-supported" {
        (r.load_n * r.span_mm.powi(3)) / (48.0 * mat.e_mpa * inertia)
    } else {
        (r.load_n * r.span_mm.powi(3)) / (3.0 * mat.e_mpa * inertia)
    };
    let sf = mat.yield_mpa / sigma.max(1e-9);
    let mass_g = (area * r.span_mm) / 1000.0 * mat.density_g_cm3;

    BeamAnalysis {
        area_mm2: area,
        inertia_mm4: inertia,
        section_modulus_mm3: w_el,
        max_moment_nmm: max_m,
        max_stress_mpa: sigma,
        yield_stress_mpa: mat.yield_mpa,
        safety_factor: sf,
        deflection_mm: defl,
        mass_g,
        passes_yield: sigma <= mat.yield_mpa,
    }
}

/// Bars of the stress diagram. An odd number puts one on midspan.
const BARS: usize = 11;
/// Clear distance between the beam and its diagram.
const DIAGRAM_GAP: f64 = 10.0;
const DIAGRAM_DEPTH: f64 = 6.0;

/// The highest bending stress in each of `BARS` equal lengths of the beam, from its left end.
/// A cantilever is fixed there and loaded at the other end, a supported beam at midspan.
pub fn stress_bars(r: &BeamRequest) -> Vec<f64> {
    let peak = analyze_beam(r).max_stress_mpa;
    let n = BARS as f64;
    (0..BARS)
        .map(|i| {
            let (from, to) = (i as f64 / n, (i + 1) as f64 / n);
            let share = if r.support_type != "simply-supported" {
                1.0 - from
            } else if to <= 0.5 {
                2.0 * to
            } else if from >= 0.5 {
                2.0 * (1.0 - from)
            } else {
                1.0
            };
            peak * share
        })
        .collect()
}

/// Colour of a stress given as its share of the yield strength.
pub fn stress_color(share: f64) -> &'static str {
    if share <= 0.5 {
        "#2e9e4f"
    } else if share <= 0.8 {
        "#e3c11f"
    } else if share <= 1.0 {
        "#e8791c"
    } else {
        "#c62828"
    }
}

/// Each bar's box. The highest one is as high as the beam.
fn bar_boxes(r: &BeamRequest, x0: f64) -> Vec<([f64; 3], [f64; 3])> {
    let bars = stress_bars(r);
    let peak = bars.iter().copied().fold(1e-9, f64::max);
    let step = r.span_mm / BARS as f64;
    let y = -DIAGRAM_GAP - DIAGRAM_DEPTH;
    bars.iter()
        .enumerate()
        .map(|(i, s)| {
            let x = x0 + step * i as f64;
            ([x, y, 0.0], [x + step, y + DIAGRAM_DEPTH, r.height_mm * s / peak])
        })
        .collect()
}

pub fn diagram_steps(r: &BeamRequest, x0: f64) -> Vec<Step> {
    bar_boxes(r, x0)
        .into_iter()
        .enumerate()
        .map(|(i, (min, max))| block_step(0, i == 0, "Stress Diagram", min, max, "join"))
        .collect()
}

/// One `appearance.assign` per colour, on the top of its bars.
pub fn diagram_looks(r: &BeamRequest, x0: f64, body: &str) -> Vec<Value> {
    let yield_mpa = material_props(&r.material).yield_mpa;
    let mut looks: Vec<(&str, Vec<Value>)> = Vec::new();
    for (stress, (min, max)) in stress_bars(r).iter().zip(bar_boxes(r, x0)) {
        let color = stress_color(stress / yield_mpa);
        let top = json!([round((min[0] + max[0]) / 2.0), round((min[1] + max[1]) / 2.0), round(max[2])]);
        match looks.iter_mut().find(|l| l.0 == color) {
            Some(l) => l.1.push(top),
            None => looks.push((color, vec![top])),
        }
    }
    looks
        .into_iter()
        .map(|(color, faces)| json!({"body": body, "faces": faces, "color": color}))
        .collect()
}

pub fn beam_steps(r: &BeamRequest, x0: f64) -> Vec<Step> {
    let b = r.width_mm;
    let h = r.height_mm;
    let t = r.wall_mm;
    let l = r.span_mm;

    match r.profile.as_str() {
        "box-section" => vec![
            block_step(
                0,
                true,
                "Structural Beam",
                [x0, 0.0, 0.0],
                [x0 + l, b, h],
                "new",
            ),
            block_step(
                0,
                false,
                "",
                [x0 - OVERRUN, t, t],
                [x0 + l + OVERRUN, b - t, h - t],
                "cut",
            ),
        ],
        "u-channel" => vec![
            block_step(
                0,
                true,
                "Structural Beam",
                [x0, 0.0, 0.0],
                [x0 + l, b, t],
                "new",
            ),
            block_step(
                0,
                false,
                "",
                [x0, 0.0, t - 0.1],
                [x0 + l, t, h],
                "join",
            ),
            block_step(
                0,
                false,
                "",
                [x0, b - t, t - 0.1],
                [x0 + l, b, h],
                "join",
            ),
        ],
        "t-beam" => vec![
            block_step(
                0,
                true,
                "Structural Beam",
                [x0, (b - t) * 0.5, 0.0],
                [x0 + l, (b + t) * 0.5, h - t + 0.1],
                "new",
            ),
            block_step(
                0,
                false,
                "",
                [x0, 0.0, h - t],
                [x0 + l, b, h],
                "join",
            ),
        ],
        _ => vec![
            // i-beam
            block_step(
                0,
                true,
                "Structural Beam",
                [x0, 0.0, 0.0],
                [x0 + l, b, t],
                "new",
            ),
            block_step(
                0,
                false,
                "",
                [x0, (b - t) * 0.5, t - 0.1],
                [x0 + l, (b + t) * 0.5, h - t + 0.1],
                "join",
            ),
            block_step(
                0,
                false,
                "",
                [x0, 0.0, h - t],
                [x0 + l, b, h],
                "join",
            ),
        ],
    }
}

pub fn bracket_request(params: &Value) -> Result<BracketRequest, PlanError> {
    let arm_length_mm = number(params, "arm_length_mm", 80.0, (30.0, 250.0))?;
    let height_mm = number(params, "height_mm", 80.0, (30.0, 250.0))?;
    let width_mm = number(params, "width_mm", 45.0, (20.0, 150.0))?;
    let thickness_mm = number(params, "thickness_mm", 6.0, (3.0, 20.0))?;
    let load_n = number(params, "load_n", 300.0, (10.0, 10_000.0))?;
    let material = choice(
        params,
        "material",
        "petg",
        &["pla", "petg", "aluminum-6061", "steel-s235"],
    )?;
    let rib_count = integer(params, "rib_count", 2, (1, 3))?;
    let hole_diameter_mm = number(params, "hole_diameter_mm", 5.5, (0.0, 14.0))?;

    if hole_diameter_mm >= width_mm * 0.45 {
        return Err(field(
            "hole_diameter_mm",
            "mounting hole is too large for the bracket width",
        ));
    }

    let r = BracketRequest {
        arm_length_mm,
        height_mm,
        width_mm,
        thickness_mm,
        load_n,
        material,
        rib_count,
        hole_diameter_mm,
    };
    if hole_diameter_mm > 0.0 && bracket_holes(&r).is_none() {
        return Err(field(
            "hole_diameter_mm",
            "no room for two screws beside the ribs; use fewer ribs, a wider bracket or smaller holes",
        ));
    }
    Ok(r)
}

/// Each rib's thickness and the y it starts at.
fn bracket_ribs(r: &BracketRequest) -> (f64, Vec<f64>) {
    let rib_t = (r.thickness_mm * 0.85).max(3.0);
    let starts = (0..r.rib_count)
        .map(|i| {
            if r.rib_count == 1 {
                (r.width_mm - rib_t) * 0.5
            } else {
                4.0 + (r.width_mm - 8.0 - rib_t) * (f64::from(i) / f64::from(r.rib_count - 1))
            }
        })
        .collect();
    (rib_t, starts)
}

/// The y of both mounting holes: at a quarter of the width from each side, moved off the ribs so
/// that a screw head of twice the hole fits, or as much of one as there is room for.
fn bracket_holes(r: &BracketRequest) -> Option<[f64; 2]> {
    let d = r.hole_diameter_mm;
    let (rib_t, ribs) = bracket_ribs(r);
    // The free strip for the first hole; the second mirrors it.
    let (from, to) = match ribs.as_slice() {
        [only] => (0.0, *only),
        [first, _] => (first + rib_t, r.width_mm * 0.5),
        [first, middle, ..] => (first + rib_t, *middle),
        [] => (0.0, r.width_mm * 0.5),
    };
    let side = d.min((to - from) * 0.5);
    if side < d * 0.5 + 0.5 {
        return None;
    }
    let y = (r.width_mm * 0.25).clamp(from + side, to - side);
    Some([y, r.width_mm - y])
}

pub fn bracket_steps(r: &BracketRequest, x0: f64) -> Vec<Step> {
    let t = r.thickness_mm;
    let mut steps = vec![
        // Horizontal base arm
        block_step(
            0,
            true,
            "Ribbed Bracket",
            [x0, 0.0, 0.0],
            [x0 + r.arm_length_mm, r.width_mm, t],
            "new",
        ),
        // Vertical wall arm
        block_step(
            0,
            false,
            "",
            [x0, 0.0, t - 0.1],
            [x0 + t, r.width_mm, r.height_mm],
            "join",
        ),
    ];

    let (rib_t, ribs) = bracket_ribs(r);
    let rib_len = r.arm_length_mm - t - 4.0;
    let rib_h = r.height_mm - t - 4.0;
    for (i, ry) in ribs.into_iter().enumerate() {
        steps.extend([
            Step {
                command: SKETCH_CREATE,
                params: json!({
                    "plane": {
                        "origin": [round(x0 + t), round(ry), round(t)],
                        "x_dir": [1.0, 0.0, 0.0],
                        "y_dir": [0.0, 0.0, 1.0],
                    }
                }),
                part: NO_BODY,
                creates: false,
            },
            Step {
                command: "sketch.line",
                params: json!({
                    "points": [
                        [0.0, 0.0],
                        [round(rib_len), 0.0],
                        [0.0, round(rib_h)],
                    ],
                    "closed": true,
                }),
                part: NO_BODY,
                creates: false,
            },
            Step {
                command: "sketch.finish",
                params: json!({}),
                part: NO_BODY,
                creates: false,
            },
            Step {
                command: "solid.extrude",
                params: json!({
                    "sketch": format!("$sketch:{i}"),
                    "distance": round(rib_t),
                    "direction": "negative",
                    "operation": "join",
                }),
                part: 0,
                creates: false,
            },
        ]);
    }

    if r.hole_diameter_mm > 0.0
        && let Some(holes) = bracket_holes(r)
    {
        let hx = x0 + r.arm_length_mm - (r.arm_length_mm * 0.2).clamp(10.0, 22.0);
        for hy in holes {
            steps.push(cylinder_step(
                0,
                false,
                "",
                [hx, hy, -OVERRUN],
                r.hole_diameter_mm,
                t + 2.0 * OVERRUN,
                "cut",
            ));
        }
    }

    steps
}

pub fn beam_reply(r: &BeamRequest, name: &str, a: &BeamAnalysis) -> Value {
    json!({
        "body": name,
        "profile": r.profile,
        "material": r.material,
        "moment_of_inertia_mm4": round(a.inertia_mm4),
        "section_modulus_mm3": round(a.section_modulus_mm3),
        "max_moment_nmm": round(a.max_moment_nmm),
        "max_stress_mpa": round(a.max_stress_mpa),
        "yield_stress_mpa": round(a.yield_stress_mpa),
        "safety_factor": round(a.safety_factor),
        "deflection_mm": round(a.deflection_mm),
        "mass_g": round(a.mass_g),
        "passes_yield": a.passes_yield,
    })
}

pub fn bracket_reply(r: &BracketRequest, name: &str) -> Value {
    let mat = material_props(&r.material);
    let moment = r.load_n * r.arm_length_mm * 0.75;
    let w_eff = (f64::from(r.rib_count) * r.thickness_mm * r.height_mm * r.height_mm) / 6.0;
    let stress = moment / w_eff.max(1.0);
    let sf = mat.yield_mpa / stress.max(1e-9);
    json!({
        "body": name,
        "material": r.material,
        "estimated_stress_mpa": round(stress),
        "safety_factor": round(sf),
        "passes_yield": stress <= mat.yield_mpa,
    })
}
