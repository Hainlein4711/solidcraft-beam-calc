#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

#[allow(dead_code)]
mod common;
mod mechanics;
mod panel;
mod stability;

#[cfg(target_arch = "wasm32")]
mod component {
    wit_bindgen::generate!({ path: "wit", world: "panel-dialog-plugin-v2" });

    use craft::plugin::types::{Datum, FieldFailure, PluginError, Value as Cell};
    use craft::plugin::{commands, forms, storage, ui_v2, user_storage};
    use exports::craft::plugin::dialog_provider;
    use exports::craft::plugin::entry::Guest;
    use exports::craft::plugin::ui_provider_v2;
    use serde_json::{Value, json};

    use crate::common::{self, MeasuredBody, PlanError, Step};
    use crate::panel::CellVal;
    use crate::{mechanics, panel, stability};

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
                "open-inspector" => run_open_inspector(),
                "refresh-panel" => run_refresh_panel(&params),
                "edit-last" => run_edit_last(false),
                "replace-last" => run_edit_last(true),
                other => Err(invalid("entry", format!("unknown entry: {other}"))),
            };
            if result.is_ok()
                && !matches!(
                    entry.as_str(),
                    "edit-last" | "replace-last" | "wall-mass-check" | "refresh-panel" | "open-inspector"
                )
            {
                let _ = commands::run("view.fit", "{}");
                if !is_preview() {
                    let saved = json!({ "entry": entry, "params": params });
                    let _ = storage::put_blob(
                        "last_run.json",
                        saved.to_string().as_bytes(),
                        false,
                        false,
                    );
                    if let Some(mat) = params.get("material").and_then(Value::as_str) {
                        let _ = user_storage::set("default_material", &json!(mat).to_string());
                    }
                }
            }
            result
        }
    }

    impl dialog_provider::Guest for Plugin {
        fn update_fields(entry: String, values: String) -> Result<String, PluginError> {
            let parsed: Value =
                serde_json::from_str(&values).map_err(|e| invalid("values", e.to_string()))?;
            let default_mat = user_storage::get("default_material")
                .ok()
                .flatten()
                .and_then(|s| serde_json::from_str::<Value>(&s).ok())
                .and_then(|v| v.as_str().map(String::from));
            Ok(panel::dialog_patches(&entry, &parsed, default_mat.as_deref()).to_string())
        }
    }

    impl ui_provider_v2::Guest for Plugin {
        fn describe() -> ui_v2::Declarations {
            declarations()
        }
        fn on_event(_event: ui_v2::UiEvent) -> Result<(), PluginError> {
            Ok(())
        }
        fn on_enter(_workspace: String) -> Result<(), PluginError> {
            Ok(())
        }
        fn on_exit(_workspace: String) -> Result<(), PluginError> {
            Ok(())
        }
    }

    fn to_data(cells: Vec<(String, CellVal)>) -> Vec<Datum> {
        cells
            .into_iter()
            .map(|(path, val)| Datum {
                path,
                value: match val {
                    CellVal::Text(t) => Cell::Text(t),
                    CellVal::Number(n) => Cell::Number(n),
                    CellVal::Flag(b) => Cell::Flag(b),
                },
            })
            .collect()
    }

    fn declarations() -> ui_v2::Declarations {
        use ui_v2::{
            BindableBool, ButtonSpec, Column, Declarations, DockZone, Field, FieldKind, FormSpec,
            Layout, Node, PanelSpec, SelectionMode, TableSpec, Widget,
        };
        let col = |key: &str, label: &str, unit: Option<&str>| Column {
            key: key.into(),
            label: label.into(),
            unit: unit.map(str::to_string),
        };
        let field = |key: &str, label: &str| Field {
            key: key.into(),
            label: label.into(),
            kind: FieldKind::Text,
            choices: Vec::new(),
            on_change: None,
        };
        Declarations {
            ui_version: 1,
            panels: vec![PanelSpec {
                id: panel::PANEL.into(),
                title: "Structural & CG Inspector".into(),
                zones: vec![DockZone::Right, DockZone::Bottom],
                layout: Layout {
                    root: 0,
                    nodes: vec![
                        Node {
                            widget: Widget::Group(vec![1, 2, 3]),
                        },
                        Node {
                            widget: Widget::Toolbar(vec![
                                ButtonSpec {
                                    label: "Refresh".into(),
                                    icon: None,
                                    entry: "refresh-panel".into(),
                                    enabled: None,
                                },
                                ButtonSpec {
                                    label: "Place CG Marker".into(),
                                    icon: None,
                                    entry: "cg-stability".into(),
                                    enabled: Some(BindableBool::Bind("/has_bodies".into())),
                                },
                            ]),
                        },
                        Node {
                            widget: Widget::Form(FormSpec {
                                bind: "/summary".into(),
                                fields: vec![
                                    field("state", "Stability"),
                                    field("cg", "Center of Mass"),
                                    field("count", "Bodies"),
                                ],
                            }),
                        },
                        Node {
                            widget: Widget::Table(TableSpec {
                                bind: "/bodies".into(),
                                row_id: "id".into(),
                                columns: vec![
                                    col("name", "Body", None),
                                    col("vol_cm3", "Volume (cm³)", None),
                                    col("eq_wall", "Eq. Wall", Some("length")),
                                ],
                                select: SelectionMode::None,
                                on_select: None,
                                on_edit: None,
                            }),
                        },
                    ],
                },
            }],
            workspaces: Vec::new(),
        }
    }

    fn is_preview() -> bool {
        commands::run("plugin.preview", "{}")
            .ok()
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            .and_then(|v| v.get("preview")?.as_bool())
            .unwrap_or(false)
    }

    /// Reopens the last dialog. With `replace` SolidCraft also takes back the step that made the
    /// part. It does so only while that step is the newest one, so later work is never lost.
    fn run_edit_last(replace: bool) -> Result<String, PluginError> {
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
        if replace && is_preview() {
            return Ok(json!({"opened": false, "entry": entry}).to_string());
        }
        match forms::open(entry, &params.to_string()) {
            Ok(()) if replace => {
                commands::run("plugin.undo_own", "{}")?;
                Ok(json!({"opened": true, "replaces": true, "entry": entry, "params": params}).to_string())
            }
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

    fn run_open_inspector() -> Result<String, PluginError> {
        let bodies = measure_bodies()?;
        ui_v2::clear_data(panel::PANEL)?;
        ui_v2::set_data(panel::PANEL, &to_data(panel::build_panel_data(&bodies)))?;
        ui_v2::show_panel(panel::PANEL, true)?;
        Ok(json!({ "body_count": bodies.len(), "panel": panel::PANEL }).to_string())
    }

    fn run_refresh_panel(params: &Value) -> Result<String, PluginError> {
        if params.get("design").is_some() {
            ui_v2::set_data(panel::PANEL, &to_data(panel::stale_panel_data()))?;
            return Ok("{}".into());
        }
        let bodies = measure_bodies()?;
        ui_v2::clear_data(panel::PANEL)?;
        ui_v2::set_data(panel::PANEL, &to_data(panel::build_panel_data(&bodies)))?;
        Ok(json!({ "body_count": bodies.len() }).to_string())
    }

    fn run_beam_sizer(params: &Value) -> Result<String, PluginError> {
        let r = mechanics::beam_request(params).map_err(from_plan)?;
        let analysis = mechanics::analyze_beam(&r);
        let bodies = measure_bodies()?;
        let x = common::origin_x(&bodies);
        let names = run_steps(&mechanics::beam_steps(&r, x), vec!["Structural Beam".into()])?;
        let mut reply = mechanics::beam_reply(&r, first(&names), &analysis);
        if params.get("stress_diagram").and_then(Value::as_bool) == Some(true) {
            let diagram = run_steps(&mechanics::diagram_steps(&r, x), vec!["Stress Diagram".into()])?;
            for look in mechanics::diagram_looks(&r, x, first(&diagram)) {
                commands::run("appearance.assign", &look.to_string())?;
            }
            reply["stress_diagram"] = json!({
                "body": first(&diagram),
                "stress_mpa": mechanics::stress_bars(&r).into_iter().map(common::round).collect::<Vec<_>>(),
            });
        }
        Ok(reply.to_string())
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
        let mut out = stability::analyze_mass(&bodies, &r).map_err(from_plan)?;
        if let Some(arr) = out.get_mut("bodies").and_then(Value::as_array_mut) {
            for row in arr.iter_mut() {
                let Some(bname) = row.get("body").and_then(Value::as_str).map(String::from) else {
                    continue;
                };
                if let Some(b) = bodies.iter().find(|m| m.name == bname) {
                    let mid = [
                        (b.min[0] + b.max[0]) * 0.5,
                        (b.min[1] + b.max[1]) * 0.5,
                        (b.min[2] + b.max[2]) * 0.5,
                    ];
                    let dist_req = json!({ "body": bname, "points": [b.com, mid] });
                    if let Ok(reply_str) =
                        commands::run("inspect.distance_to_body", &dist_req.to_string())
                        && let Ok(reply_val) = parse(&reply_str)
                        && let Some(min_d) = panel::min_distance_from_reply(&reply_val)
                        && let Some(obj) = row.as_object_mut()
                    {
                        obj.insert("min_center_clearance_mm".into(), json!(common::round(min_d)));
                    }
                }
            }
        }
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
            PlanError::Field { field, reason } => PluginError::InvalidInput(FieldFailure {
                field: field.into(),
                reason,
            }),
        }
    }

    export!(Plugin);
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::common::MeasuredBody;
    use crate::{mechanics, panel, stability};

    #[test]
    fn cantilever_deflection_and_stress_are_exact() {
        let r = mechanics::beam_request(&json!({
            "span_mm": 300.0,
            "load_n": 250.0,
            "support_type": "cantilever",
            "profile": "i-beam",
            "material": "aluminum-6061",
            "width_mm": 30.0,
            "height_mm": 40.0,
            "wall_mm": 4.0
        }))
        .unwrap();
        let a = mechanics::analyze_beam(&r);
        assert!((a.max_moment_nmm - 75_000.0).abs() < 1e-6);
        assert!(a.safety_factor > 1.0 && a.passes_yield);
        assert!(a.deflection_mm > 0.01 && a.deflection_mm < 2.0);
    }

    #[test]
    fn stress_bars_follow_the_bending_moment() {
        let cantilever = mechanics::beam_request(&json!({})).unwrap();
        let peak = mechanics::analyze_beam(&cantilever).max_stress_mpa;
        let bars = mechanics::stress_bars(&cantilever);
        assert_eq!(bars.len(), 11);
        // fixed at the left end: the peak is there and the stress falls in a straight line
        assert!((bars[0] - peak).abs() < 1e-9);
        assert!((bars[10] - peak / 11.0).abs() < 1e-9);

        let pinned = mechanics::beam_request(&json!({"support_type": "simply-supported"})).unwrap();
        let peak = mechanics::analyze_beam(&pinned).max_stress_mpa;
        let bars = mechanics::stress_bars(&pinned);
        // loaded at midspan: the peak is in the middle, both halves mirror each other
        assert!((bars[5] - peak).abs() < 1e-9);
        assert!((bars[0] - peak * 2.0 / 11.0).abs() < 1e-9);
        for i in 0..5 {
            assert!((bars[i] - bars[10 - i]).abs() < 1e-9);
        }
    }

    #[test]
    fn stress_colours_warn_before_yield() {
        assert_eq!(mechanics::stress_color(0.2), mechanics::stress_color(0.5));
        let steps: Vec<&str> = [0.5, 0.8, 1.0, 1.01].map(mechanics::stress_color).to_vec();
        for i in 1..steps.len() {
            assert_ne!(steps[i - 1], steps[i]);
        }
    }

    #[test]
    fn stress_diagram_stands_in_front_of_the_beam_and_paints_every_bar() {
        let r = mechanics::beam_request(&json!({"load_n": 5000})).unwrap();
        let steps = mechanics::diagram_steps(&r, 100.0);
        assert_eq!(steps.len(), 11);
        assert_eq!(steps[0].params["corner"], serde_json::json!([100.0, -16.0, 0.0]));
        assert_eq!(steps[0].params["height"], r.height_mm);
        let paint = mechanics::diagram_looks(&r, 100.0, "Stress Diagram");
        let faces: usize = paint.iter().map(|p| p["faces"].as_array().unwrap().len()).sum();
        assert_eq!(faces, 11);
        assert!(paint.len() > 1);
    }

    #[test]
    fn box_section_inertia_matches_hollow_rectangle() {
        let r = mechanics::beam_request(&json!({
            "profile": "box-section",
            "width_mm": 40.0,
            "height_mm": 60.0,
            "wall_mm": 5.0
        }))
        .unwrap();
        let a = mechanics::analyze_beam(&r);
        let expected_i = (40.0 * 60.0_f64.powi(3) - 30.0 * 50.0_f64.powi(3)) / 12.0;
        assert!((a.inertia_mm4 - expected_i).abs() < 1e-4);
    }

    #[test]
    fn t_beam_neutral_axis_shifts_upward() {
        let r = mechanics::beam_request(&json!({
            "profile": "t-beam",
            "width_mm": 40.0,
            "height_mm": 40.0,
            "wall_mm": 4.0
        }))
        .unwrap();
        let a = mechanics::analyze_beam(&r);
        assert!(a.inertia_mm4 > 0.0 && a.section_modulus_mm3 > 0.0);
    }

    #[test]
    fn beam_rejects_wall_exceeding_half_width() {
        let err = mechanics::beam_request(&json!({
            "width_mm": 20.0,
            "wall_mm": 10.0
        }))
        .unwrap_err();
        assert!(matches!(
            err,
            crate::common::PlanError::Field { field: "wall_mm", .. }
        ));
    }

    #[test]
    fn cg_stability_computes_weighted_com_and_tip_angle() {
        let bodies = vec![
            MeasuredBody {
                name: "Base".into(),
                volume_mm3: 1000.0,
                area_mm2: 600.0,
                com: [10.0, 10.0, 5.0],
                min: [0.0, 0.0, 0.0],
                max: [20.0, 20.0, 10.0],
            },
            MeasuredBody {
                name: "Top".into(),
                volume_mm3: 1000.0,
                area_mm2: 600.0,
                com: [10.0, 10.0, 15.0],
                min: [5.0, 5.0, 10.0],
                max: [15.0, 15.0, 20.0],
            },
        ];
        let rep = stability::compute_cg(&bodies).unwrap();
        assert_eq!(rep.body_count, 2);
        assert!((rep.cg[2] - 10.0).abs() < 1e-6);
        assert!((rep.tip_angle_deg - 45.0).abs() < 1e-6);
        assert!(rep.stable_upright);
    }

    #[test]
    fn cg_stability_rejects_empty_design() {
        let err = stability::compute_cg(&[]).unwrap_err();
        assert!(matches!(
            err,
            crate::common::PlanError::Field { field: "design", .. }
        ));
    }

    #[test]
    fn ribbed_bracket_builds_arms_ribs_and_holes() {
        let r = mechanics::bracket_request(&json!({
            "rib_count": 3,
            "hole_diameter_mm": 6.0
        }))
        .unwrap();
        let steps = mechanics::bracket_steps(&r, 0.0);
        // 2 arms + 3 triangular gusset ribs + 2 holes = 16 steps
        assert_eq!(steps.len(), 16);
    }

    #[test]
    fn ribbed_bracket_refuses_holes_that_the_ribs_would_cover() {
        let err = mechanics::bracket_request(&json!({"width_mm": 20, "rib_count": 2})).unwrap_err();
        assert!(format!("{err:?}").contains("hole_diameter_mm"));
        mechanics::bracket_request(&json!({"width_mm": 20, "rib_count": 2, "hole_diameter_mm": 0})).unwrap();
    }

    #[test]
    fn wall_mass_check_computes_density_and_wall_ratio() {
        let bodies = vec![MeasuredBody {
            name: "Plate".into(),
            volume_mm3: 20_000.0,
            area_mm2: 10_000.0,
            com: [50.0, 50.0, 2.0],
            min: [0.0, 0.0, 0.0],
            max: [100.0, 100.0, 2.0],
        }];
        let req = stability::mass_request(&json!({
            "targets": [{ "type": "body", "name": "Plate" }],
            "material": "aluminum-6061"
        }))
        .unwrap();
        let out = stability::analyze_mass(&bodies, &req).unwrap();
        assert_eq!(out["total_mass_g"], 54.0);
        assert_eq!(out["bodies"][0]["equivalent_wall_mm"], 4.0);
    }

    #[test]
    fn dialog_hook_returns_live_stress_hint_and_user_default() {
        let patch = panel::dialog_patches(
            "beam-sizer",
            &json!({ "span_mm": 300.0, "load_n": 250.0 }),
            Some("steel-s235"),
        );
        let hint = patch["load_n"]["hint"].as_str().unwrap();
        assert!(hint.contains("MPa"));
        assert!(hint.contains("SF:"));
        assert_eq!(patch["material"]["default"], "steel-s235");
    }

    #[test]
    fn panel_data_sets_has_bodies_flag_and_min_distance() {
        let data = panel::build_panel_data(&[]);
        assert!(matches!(data[0].1, panel::CellVal::Flag(false)));
        let min_d = panel::min_distance_from_reply(&json!({
            "results": [{ "distance_mm": -3.5 }, { "distance_mm": -1.25 }]
        }));
        assert_eq!(min_d, Some(1.25));
    }
}
