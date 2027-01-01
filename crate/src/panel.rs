use serde_json::{Value, json};

use crate::common::{MeasuredBody, round};
use crate::{mechanics, stability};

pub const PANEL: &str = "structural-inspector";

#[derive(Debug, Clone, PartialEq)]
pub enum CellVal {
    Text(String),
    Number(f64),
    Flag(bool),
}

pub fn build_panel_data(bodies: &[MeasuredBody]) -> Vec<(String, CellVal)> {
    let mut out = Vec::new();
    let has_bodies = !bodies.is_empty();
    out.push(("/has_bodies".into(), CellVal::Flag(has_bodies)));

    for (idx, b) in bodies.iter().enumerate() {
        let prefix = format!("/bodies/{idx}");
        let eq_wall = if b.area_mm2 > 1e-6 {
            round(2.0 * b.volume_mm3 / b.area_mm2)
        } else {
            0.0
        };
        let vol_cm3 = round(b.volume_mm3 / 1000.0);
        out.push((format!("{prefix}/id"), CellVal::Text(b.name.clone())));
        out.push((format!("{prefix}/name"), CellVal::Text(b.name.clone())));
        out.push((format!("{prefix}/vol_cm3"), CellVal::Number(vol_cm3)));
        out.push((format!("{prefix}/eq_wall"), CellVal::Number(eq_wall)));
    }

    if let Ok(rep) = stability::compute_cg(bodies) {
        out.push((
            "/summary/state".into(),
            CellVal::Text(if rep.stable_upright {
                format!("Stable (tip {:.1}°)", rep.tip_angle_deg)
            } else {
                "Unstable CG".into()
            }),
        ));
        out.push((
            "/summary/cg".into(),
            CellVal::Text(format!(
                "({:.1}, {:.1}, {:.1}) mm",
                rep.cg[0], rep.cg[1], rep.cg[2]
            )),
        ));
        out.push((
            "/summary/count".into(),
            CellVal::Text(format!("{} body/bodies", rep.body_count)),
        ));
    } else {
        out.push(("/summary/state".into(), CellVal::Text("No bodies yet".into())));
        out.push(("/summary/cg".into(), CellVal::Text("—".into())));
        out.push(("/summary/count".into(), CellVal::Text("0 bodies".into())));
    }

    out
}

pub fn stale_panel_data() -> Vec<(String, CellVal)> {
    vec![(
        "/summary/state".into(),
        CellVal::Text("Design changed — click Refresh".into()),
    )]
}

pub fn dialog_patches(entry: &str, values: &Value, default_material: Option<&str>) -> Value {
    match entry {
        "beam-sizer" => {
            let mut patched = values.clone();
            if patched.get("material").is_none()
                && let Some(mat) = default_material
                && let Some(obj) = patched.as_object_mut()
            {
                obj.insert("material".into(), json!(mat));
            }
            let Ok(req) = mechanics::beam_request(&patched) else {
                return json!({});
            };
            let a = mechanics::analyze_beam(&req);
            let status = if a.passes_yield { "PASS" } else { "OVER YIELD" };
            let mut out = json!({
                "load_n": {
                    "hint": format!(
                        "Stress: {:.1} MPa | Deflection: {:.3} mm | SF: {:.2} ({})",
                        a.max_stress_mpa, a.deflection_mm, a.safety_factor, status
                    )
                },
                "material": {
                    "hint": format!(
                        "Mass: {:.1} g | I: {:.0} mm^4 | Yield: {:.0} MPa",
                        a.mass_g, a.inertia_mm4, a.yield_stress_mpa
                    )
                }
            });
            if let Some(mat) = default_material
                && ["pla", "petg", "aluminum-6061", "steel-s235", "oak"].contains(&mat)
            {
                out["material"]["default"] = json!(mat);
            }
            out
        }
        "ribbed-bracket" => {
            let Ok(req) = mechanics::bracket_request(values) else {
                return json!({});
            };
            let mat = mechanics::material_props(&req.material);
            let lever_mm = (req.arm_length_mm - req.thickness_mm).max(5.0);
            let moment_nmm = req.load_n * lever_mm;
            let approx_z = req.width_mm * req.thickness_mm.powi(2) / 6.0;
            let approx_stress = moment_nmm / approx_z.max(1e-3);
            let sf = mat.yield_mpa / approx_stress.max(1e-3);
            json!({
                "load_n": {
                    "hint": format!(
                        "Root moment: {:.0} Nmm | Ribs: {} | Unribbed SF: {:.2}",
                        moment_nmm, req.rib_count, sf
                    )
                }
            })
        }
        _ => json!({}),
    }
}

pub fn min_distance_from_reply(reply: &Value) -> Option<f64> {
    let arr = reply.get("results")?.as_array()?;
    let mut best: Option<f64> = None;
    for r in arr {
        if let Some(d) = r.get("distance_mm").and_then(Value::as_f64) {
            let abs_d = d.abs();
            best = Some(match best {
                Some(prev) => prev.min(abs_d),
                None => abs_d,
            });
        }
    }
    best
}
