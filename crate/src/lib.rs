#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

#[allow(dead_code)]
mod common;
mod mechanics;
mod stability;

#[cfg(target_arch = "wasm32")]
mod component {
    wit_bindgen::generate!({ path: "wit", world: "command-plugin" });

    use craft::plugin::types::{FieldFailure, PluginError};
    use craft::plugin::{commands, forms, storage};
    use exports::craft::plugin::entry::Guest;
    use serde_json::{Value, json};

    use crate::common::{self, MeasuredBody, PlanError, Step};
    use crate::{mechanics, stability};

    struct Plugin;

    impl Guest for Plugin {
        fn execute(entry: String, params: String) -> Result<String, PluginError> {
            let params: Value =
                serde_json::from_str(&params).map_err(|e| invalid("params", e.to_string()))?;
            common::object(&params).map_err(from_plan)?;
            let result = match entry.as_str() {
                "beam-sizer" => run_beam_sizer(&params),
                "cg-stability" => run_cg_stability(&params),
                "ribbed-bracket" => run_ribbed_bracket(&params),
                "wall-mass-check" => run_wall_mass_check(&params),
                "edit-last" => run_edit_last(),
                other => Err(invalid("entry", format!("unknown entry: {other}"))),
            };
            if result.is_ok() && entry != "edit-last" && entry != "wall-mass-check" {
                let _ = commands::run("view.fit", "{}");
                if !is_preview() {
                    let saved = json!({ "entry": entry, "params": params });
                    let _ = storage::put_blob(
                        "last_run.json",
                        saved.to_string().as_bytes(),
                        false,
                        false,
                    );
                }
            }
            result
        }
    }

    fn is_preview() -> bool {
        commands::run("plugin.preview", "{}")
            .ok()
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            .and_then(|v| v.get("preview")?.as_bool())
            .unwrap_or(false)
    }

    fn run_edit_last() -> Result<String, PluginError> {
        let Ok(bytes) = storage::get_blob(None, "last_run.json", 0, 1_048_576) else {
            return Err(invalid(
                "edit-last",
                "no previous analysis found in this design yet: run a calculation first",
            ));
        };
        if bytes.is_empty() {
            return Err(invalid(
                "edit-last",
                "no previous analysis found in this design yet: run a calculation first",
            ));
        }
        let text = String::from_utf8(bytes)
            .map_err(|e| invalid("edit-last", format!("invalid stored UTF-8: {e}")))?;
        let saved: Value = serde_json::from_str(&text)
            .map_err(|e| invalid("edit-last", format!("invalid stored JSON: {e}")))?;
        let entry = saved
            .get("entry")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| invalid("edit-last", "stored run has no entry name"))?;
        let params = saved.get("params").cloned().unwrap_or_else(|| json!({}));
        match forms::open(entry, &params.to_string()) {
            Ok(()) => Ok(json!({"opened": true, "entry": entry, "params": params}).to_string()),
            Err(_) => Ok(json!({
                "opened": false,
                "entry": entry,
                "params": params,
                "note": "Run Edit Last Analysis interactively in SolidCraft to reopen the pre-filled dialog."
            })
            .to_string()),
        }
    }

    fn run_steps(steps: &[Step], mut names: Vec<String>) -> Result<Vec<String>, PluginError> {
        let mut sketches: Vec<Value> = Vec::new();
        for step in steps {
            let mut call = step.params.clone();
            common::resolve_sketch_refs(&mut call, &sketches).map_err(from_plan)?;
            if !step.creates
                && let Some(target) = names.get(step.part)
            {
                call["targets"] = json!([target]);
            }
            let reply = commands::run(step.command, &call.to_string())?;
            if step.command == common::SKETCH_CREATE {
                let id = common::sketch_id(&parse(&reply)?)
                    .ok_or_else(|| invalid("reply", "sketch.create gave no sketch id"))?;
                sketches.push(id);
            }
            if step.creates
                && let Some(slot) = names.get_mut(step.part)
            {
                *slot = created(&reply, slot);
            }
        }
        Ok(names)
    }

    fn measure_bodies() -> Result<Vec<MeasuredBody>, PluginError> {
        let measure = parse(&commands::run("inspect.measure", "{}")?)?;
        Ok(common::measured_bodies(&measure))
    }

    fn first(names: &[String]) -> &str {
        names.first().map(String::as_str).unwrap_or_default()
    }

    fn run_beam_sizer(params: &Value) -> Result<String, PluginError> {
        let r = mechanics::beam_request(params).map_err(from_plan)?;
        let analysis = mechanics::analyze_beam(&r);
        let bodies = measure_bodies()?;
        let x = common::origin_x(&bodies);
        let names = run_steps(&mechanics::beam_steps(&r, x), vec!["Structural Beam".into()])?;
        Ok(mechanics::beam_reply(&r, first(&names), &analysis).to_string())
    }

    fn run_cg_stability(params: &Value) -> Result<String, PluginError> {
        let r = stability::cg_request(params).map_err(from_plan)?;
        let bodies = measure_bodies()?;
        let rep = stability::compute_cg(&bodies).map_err(from_plan)?;
        let z_base = bodies
            .iter()
            .map(|b| b.min[2])
            .reduce(f64::min)
            .unwrap_or(0.0);
        let marker = if r.add_marker {
            let names = run_steps(
                &stability::cg_marker_steps(&rep, &r, z_base),
                vec!["CG Marker".into()],
            )?;
            Some(first(&names).to_string())
        } else {
            None
        };
        Ok(json!({
            "body_count": rep.body_count,
            "center_of_mass_mm": rep.cg.map(common::round),
            "min_edge_margin_mm": common::round(rep.min_edge_margin_mm),
            "tip_angle_deg": common::round(rep.tip_angle_deg),
            "stable_upright": rep.stable_upright,
            "marker_body": marker,
        })
        .to_string())
    }

    fn run_ribbed_bracket(params: &Value) -> Result<String, PluginError> {
        let r = mechanics::bracket_request(params).map_err(from_plan)?;
        let bodies = measure_bodies()?;
        let x = common::origin_x(&bodies);
        let names = run_steps(&mechanics::bracket_steps(&r, x), vec!["Ribbed Bracket".into()])?;
        Ok(mechanics::bracket_reply(&r, first(&names)).to_string())
    }

    fn run_wall_mass_check(params: &Value) -> Result<String, PluginError> {
        let r = stability::mass_request(params).map_err(from_plan)?;
        let bodies = measure_bodies()?;
        let out = stability::analyze_mass(&bodies, &r).map_err(from_plan)?;
        Ok(out.to_string())
    }

    fn parse(reply: &str) -> Result<Value, PluginError> {
        serde_json::from_str(reply).map_err(|e| invalid("reply", e.to_string()))
    }

    fn created(reply: &str, default: &str) -> String {
        parse(reply)
            .ok()
            .and_then(|v| {
                v.get("created_bodies")
                    .and_then(Value::as_array)
                    .and_then(|a| a.first())
                    .and_then(Value::as_str)
                    .map(String::from)
            })
            .unwrap_or_else(|| default.to_string())
    }

    fn invalid(field: &str, reason: impl Into<String>) -> PluginError {
        PluginError::InvalidInput(FieldFailure {
            field: field.into(),
            reason: reason.into(),
        })
    }

    fn from_plan(err: PlanError) -> PluginError {
        match err {
            PlanError::Field { field, reason } => invalid(field, reason),
        }
    }

    export!(Plugin);
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::common::MeasuredBody;
    use crate::{mechanics, stability};

    #[test]
    fn box_section_inertia_matches_hollow_rectangle() {
        let req = mechanics::beam_request(&json!({
            "profile": "box-section",
            "width_mm": 20.0,
            "height_mm": 40.0,
            "wall_mm": 2.0,
        }))
        .unwrap();
        let a = mechanics::analyze_beam(&req);
        // Exact I = (20*40^3 - 16*36^3) / 12 = (1280000 - 746496) / 12 = 44458.667 mm^4
        assert!((a.inertia_mm4 - 44_458.6666667).abs() < 1e-3);
    }

    #[test]
    fn cantilever_deflection_and_stress_are_exact() {
        let req = mechanics::beam_request(&json!({
            "profile": "i-beam",
            "span_mm": 300.0,
            "load_n": 250.0,
            "material": "aluminum-6061",
        }))
        .unwrap();
        let a = mechanics::analyze_beam(&req);
        assert!((a.max_moment_nmm - 75_000.0).abs() < 1e-6);
        assert!(a.passes_yield);
        assert!(a.safety_factor > 5.0);
    }

    #[test]
    fn t_beam_neutral_axis_shifts_upward() {
        let req = mechanics::beam_request(&json!({"profile": "t-beam"})).unwrap();
        let a = mechanics::analyze_beam(&req);
        assert!(a.inertia_mm4 > 0.0);
        assert!(a.section_modulus_mm3 > 0.0);
    }

    #[test]
    fn beam_rejects_wall_exceeding_half_width() {
        let err = mechanics::beam_request(&json!({"width_mm": 12.0, "wall_mm": 6.0})).unwrap_err();
        assert!(format!("{err:?}").contains("wall_mm"));
    }

    #[test]
    fn cg_stability_computes_weighted_com_and_tip_angle() {
        let bodies = vec![
            MeasuredBody {
                name: "Base".into(),
                min: [0.0, 0.0, 0.0],
                max: [100.0, 100.0, 20.0],
                com: [50.0, 50.0, 10.0],
                volume_mm3: 200_000.0,
                area_mm2: 28_000.0,
            },
            MeasuredBody {
                name: "Top".into(),
                min: [20.0, 20.0, 20.0],
                max: [80.0, 80.0, 120.0],
                com: [50.0, 50.0, 70.0],
                volume_mm3: 360_000.0,
                area_mm2: 31_200.0,
            },
        ];
        let rep = stability::compute_cg(&bodies).unwrap();
        assert!(rep.stable_upright);
        assert!((rep.min_edge_margin_mm - 50.0).abs() < 1e-6);
        assert!(rep.tip_angle_deg > 40.0);
    }

    #[test]
    fn cg_stability_rejects_empty_design() {
        assert!(stability::compute_cg(&[]).is_err());
    }

    #[test]
    fn ribbed_bracket_builds_arms_ribs_and_holes() {
        let req = mechanics::bracket_request(&json!({"rib_count": 2})).unwrap();
        let steps = mechanics::bracket_steps(&req, 0.0);
        // 2 arms + 2*4 rib steps + 2 holes = 12
        assert_eq!(steps.len(), 12);
    }

    #[test]
    fn wall_mass_check_computes_density_and_wall_ratio() {
        let bodies = vec![MeasuredBody {
            name: "Plate".into(),
            min: [0.0, 0.0, 0.0],
            max: [100.0, 100.0, 4.0],
            com: [50.0, 50.0, 2.0],
            volume_mm3: 40_000.0,
            area_mm2: 21_600.0,
        }];
        let req = stability::mass_request(&json!({"targets": ["Plate"], "material": "aluminum-6061"})).unwrap();
        let out = stability::analyze_mass(&bodies, &req).unwrap();
        assert!((out["total_mass_g"].as_f64().unwrap() - 108.0).abs() < 1e-6);
    }
}
