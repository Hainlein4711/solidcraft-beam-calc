use serde_json::{Value, json};

use crate::common::{
    MeasuredBody, PlanError, Step, block_step, boolean, choice, cylinder_step, field, number,
    round, selection_bodies,
};
use crate::mechanics::material_props;

#[derive(Debug, Clone, PartialEq)]
pub struct CgRequest {
    pub marker_size_mm: f64,
    pub add_marker: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CgReport {
    pub body_count: usize,
    pub cg: [f64; 3],
    pub footprint_min: [f64; 2],
    pub footprint_max: [f64; 2],
    pub min_edge_margin_mm: f64,
    pub tip_angle_deg: f64,
    pub stable_upright: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MassCheckRequest {
    pub targets: Vec<String>,
    pub material: String,
}

pub fn cg_request(params: &Value) -> Result<CgRequest, PlanError> {
    let marker_size_mm = number(params, "marker_size_mm", 10.0, (4.0, 30.0))?;
    let add_marker = boolean(params, "add_marker", true)?;
    Ok(CgRequest {
        marker_size_mm,
        add_marker,
    })
}

pub fn compute_cg(bodies: &[MeasuredBody]) -> Result<CgReport, PlanError> {
    if bodies.is_empty() {
        return Err(field(
            "design",
            "no bodies found in the design to analyze center of mass",
        ));
    }
    let mut sum_v = 0.0_f64;
    let mut w_com = [0.0_f64; 3];
    let mut min_xy = [f64::INFINITY; 2];
    let mut max_xy = [f64::NEG_INFINITY; 2];
    let mut min_z = f64::INFINITY;

    for b in bodies {
        let v = b.volume_mm3.max(1e-6);
        sum_v += v;
        for i in 0..3 {
            w_com[i] += b.com[i] * v;
        }
        min_xy[0] = min_xy[0].min(b.min[0]);
        min_xy[1] = min_xy[1].min(b.min[1]);
        max_xy[0] = max_xy[0].max(b.max[0]);
        max_xy[1] = max_xy[1].max(b.max[1]);
        min_z = min_z.min(b.min[2]);
    }

    let cg = [w_com[0] / sum_v, w_com[1] / sum_v, w_com[2] / sum_v];
    let margins = [
        cg[0] - min_xy[0],
        max_xy[0] - cg[0],
        cg[1] - min_xy[1],
        max_xy[1] - cg[1],
    ];
    let min_edge = margins.into_iter().fold(f64::INFINITY, f64::min);
    let height_above_base = (cg[2] - min_z).max(1e-3);
    let tip_angle_deg = if min_edge <= 0.0 {
        0.0
    } else {
        (min_edge / height_above_base).atan().to_degrees()
    };

    Ok(CgReport {
        body_count: bodies.len(),
        cg,
        footprint_min: min_xy,
        footprint_max: max_xy,
        min_edge_margin_mm: min_edge,
        tip_angle_deg,
        stable_upright: min_edge > 0.0,
    })
}

pub fn cg_marker_steps(rep: &CgReport, r: &CgRequest, z_base: f64) -> Vec<Step> {
    let s = r.marker_size_mm;
    let [cx, cy, cz] = rep.cg;
    let pin_h = (cz - z_base).max(s);
    vec![
        // Vertical plumb line from z_base to CG
        cylinder_step(
            0,
            true,
            "CG Marker",
            [cx, cy, z_base],
            (s * 0.22).max(1.5),
            pin_h,
            "new",
        ),
        // Crosshair bar X
        block_step(
            0,
            false,
            "",
            [cx - s * 0.5, cy - s * 0.12, cz - s * 0.12],
            [cx + s * 0.5, cy + s * 0.12, cz + s * 0.12],
            "join",
        ),
        // Crosshair bar Y
        block_step(
            0,
            false,
            "",
            [cx - s * 0.12, cy - s * 0.5, cz - s * 0.12],
            [cx + s * 0.12, cy + s * 0.5, cz + s * 0.12],
            "join",
        ),
    ]
}

pub fn mass_request(params: &Value) -> Result<MassCheckRequest, PlanError> {
    let targets = selection_bodies(params, "targets")?;
    let material = choice(
        params,
        "material",
        "aluminum-6061",
        &["pla", "petg", "aluminum-6061", "steel-s235", "oak"],
    )?;
    Ok(MassCheckRequest { targets, material })
}

pub fn analyze_mass(bodies: &[MeasuredBody], r: &MassCheckRequest) -> Result<Value, PlanError> {
    let mat = material_props(&r.material);
    let mut rows = Vec::new();
    let mut total_mass_g = 0.0;
    let mut total_vol = 0.0;

    for target in &r.targets {
        let b = bodies
            .iter()
            .find(|m| m.name == *target)
            .ok_or_else(|| field("targets", format!("body '{target}' was not found")))?;
        let mass_g = (b.volume_mm3 / 1000.0) * mat.density_g_cm3;
        let eq_wall_mm = if b.area_mm2 > 1e-6 {
            2.0 * b.volume_mm3 / b.area_mm2
        } else {
            0.0
        };
        let env_vol = ((b.max[0] - b.min[0]) * (b.max[1] - b.min[1]) * (b.max[2] - b.min[2]))
            .max(1e-6);
        let fill_pct = (b.volume_mm3 / env_vol) * 100.0;
        total_mass_g += mass_g;
        total_vol += b.volume_mm3;
        rows.push(json!({
            "body": b.name,
            "volume_mm3": round(b.volume_mm3),
            "area_mm2": round(b.area_mm2),
            "mass_g": round(mass_g),
            "equivalent_wall_mm": round(eq_wall_mm),
            "envelope_fill_pct": round(fill_pct),
        }));
    }

    Ok(json!({
        "material": r.material,
        "density_g_cm3": mat.density_g_cm3,
        "total_volume_mm3": round(total_vol),
        "total_mass_g": round(total_mass_g),
        "bodies": rows,
    }))
}
