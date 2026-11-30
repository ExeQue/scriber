//! MCP tools for machines, the material library and the document's laser setup.

use super::{Server, ToolResult, fail, ok};
use crate::library::{self, Category, Machine, Material, Operation, Setting};
use crate::model::State;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::schemars::{self, JsonSchema};
use rmcp::{tool, tool_router};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ListMaterials {
    /// Only materials with settings for this machine id (and only those settings).
    pub machine: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct LaserSetup {
    /// Machine id; "" = none; missing = unchanged.
    pub machine: Option<String>,
    /// Laser module id of the machine; missing = unchanged, or the machine's first module when the machine changes.
    pub laser: Option<String>,
    /// Material id; "" = none; missing = unchanged.
    pub material: Option<String>,
    /// Also set the material (canvas) size to the machine's work area.
    #[serde(default)]
    pub use_work_area: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SaveMachine {
    /// The whole machine; replaces the one with the same id (built-ins too: the user's copy wins).
    pub machine: Machine,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SaveMaterial {
    /// Existing material to change; missing = add a new one (name and thickness needed).
    pub id: Option<String>,
    pub name: Option<String>,
    /// mm
    pub thickness: Option<f64>,
    /// What kind of material (for filtering); a new material without one is "other".
    pub category: Option<Category>,
    pub notes: Option<String>,
    /// The sheet's colour in the laser preview as [r, g, b] (0-255); [] clears it (back to wood).
    pub color: Option<Vec<u8>>,
    /// The colour a full burn leaves in the laser preview as [r, g, b] (e.g. dark brown on kraft,
    /// silver on black metal card); [] clears it (back to a darker shade of the sheet).
    pub burn_colour: Option<Vec<u8>>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SetMaterialTexture {
    /// Material id.
    pub material: String,
    /// A PNG or JPEG picture of the material's surface (absolute path); "" removes it.
    pub image: Option<String>,
    /// A greyscale height map (light = high) for grain or roughness (absolute path); "" removes it.
    pub bump: Option<String>,
    /// The size in mm the pictures cover on the sheet, [width, height]; they repeat beyond it.
    /// Needed the first time.
    pub size: Option<[f64; 2]>,
    /// How strong the bump map looks, 0 to 1; default 0.5.
    pub bump_strength: Option<f64>,
    /// How the pictures continue beyond size, across and down: repeat (default) or mirror (every
    /// other copy mirrored, so copies meet without a seam).
    pub tiling: Option<crate::library::textures::Tiling>,
    /// A picture of a cut edge for the side walls, top face at the top; its height is the
    /// material's thickness (absolute path); "" removes it. Without one the walls keep their
    /// colour (charred on wood).
    pub side: Option<String>,
    /// How long a stretch of edge (mm) the side picture covers; default 50.
    pub side_length: Option<f64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SetMaterialSetting {
    /// Material id.
    pub material: String,
    /// Replaces the setting for the same machine, laser, operation and profile name (name "" or missing = the default profile).
    #[serde(flatten)]
    pub setting: Setting,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct DeleteMaterial {
    /// Material id (list_materials).
    pub id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct DeleteMaterialSetting {
    /// Material id.
    pub material: String,
    /// Machine id.
    pub machine: String,
    /// Laser module id of that machine.
    pub laser: String,
    pub operation: Operation,
    /// Profile name; "" or missing = the default (unnamed) profile.
    #[serde(default)]
    pub name: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct DeleteMachine {
    /// Machine id (list_machines).
    pub id: String,
    /// Delete it even though materials have settings for it (those settings stay, unused).
    #[serde(default)]
    pub force: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct RestoreMachine {
    /// Id of a deleted built-in machine.
    pub id: String,
}

/// The settings that apply to the document, per operation.
fn setup(s: &State) -> Value {
    let lib = library::get();
    let machine = s.machine.as_deref().and_then(|id| lib.machine(id));
    let settings: serde_json::Map<String, Value> = Operation::ALL
        .iter()
        .map(|op| {
            let setting = match (&s.machine, &s.material) {
                (Some(m), Some(mat)) => lib.setting(m, s.laser.as_deref(), mat, *op),
                _ => None,
            };
            (serde_json::to_value(op).unwrap().as_str().unwrap().to_string(), json!(setting))
        })
        .collect();
    json!({
        "machine": machine, "laser": s.laser,
        "material": s.material.as_deref().and_then(|id| lib.material(id)).map(|m| json!({"id": m.id, "name": m.name, "thickness": m.thickness, "notes": m.notes})),
        "settings": settings,
        "layers": s.layers.iter().map(|l| json!({
            "id": l.id, "name": l.name, "op": l.op, "visible": l.visible, "profile": l.profile,
            "setting": crate::model::layer::op_operation(l.op).and_then(|op| l.setting(s, &lib, op)),
        })).collect::<Vec<_>>(),
        "material_size": [s.width, s.height],
        "work_area": machine.map(|m| m.area(s.laser.as_deref())),
    })
}

#[tool_router(router = laser_router, vis = "pub(super)")]
impl Server {
    #[tool(description = "List the machines (laser cutters) the user has: work area in mm, laser modules with type, power and what each can do, image_modes (how its software can engrave images: greyscale or a dither; the first is the default, pick one per engrave layer with update_layer image_mode), notes and the source of the numbers.")]
    fn list_machines(&self) -> ToolResult {
        // Image mode sets as their lists, so the modes can be read here.
        ok(json!(library::get().machines.iter().map(library::Machine::inlined).collect::<Vec<_>>()))
    }

    #[tool(description = "List the material library: each material with its thickness, color (preview sheet colour [r, g, b], missing = wood), burn_colour (the colour a full burn leaves in the preview, missing = a darker shade of the sheet) and laser settings per machine, laser module and operation (cut, score, engrave): power %, speed mm/s, passes, and for engrave line_interval (mm between lines; tell people lines per cm = 10 / line_interval) and bidirectional, and preview_opacity (0-1, how dark the burn looks in the preview; missing = from the energy).")]
    fn list_materials(&self, Parameters(p): Parameters<ListMaterials>) -> ToolResult {
        let lib = library::get();
        let Some(machine) = p.machine else { return ok(json!(lib.materials)) };
        let list: Vec<Material> = lib
            .materials
            .iter()
            .filter_map(|m| {
                let settings: Vec<Setting> = m.settings.iter().filter(|s| s.machine == machine).cloned().collect();
                (!settings.is_empty()).then(|| Material { settings, ..m.clone() })
            })
            .collect();
        ok(json!(list))
    }

    #[tool(description = "Pre-flight check before lasering: open shapes set to cut, lines on top of each other, shapes outside the material or the machine's work area, details smaller than the beam, text too small to read, and operations without settings for the chosen machine and material. Each warning has a severity (error/warning), a plain text and the item ids involved. time estimates the laser time in seconds per operation (cut, score, engrave) and in total: the time the beam is on, from line lengths and engraved areas (area / line interval) at the layer's speed and passes. Moves between shapes, acceleration and overscan are not counted, so the real job takes longer; unknown lists items without a setting, left out.")]
    fn preflight_check(&self) -> ToolResult {
        let lib = library::get();
        let s = &self.doc.lock().s;
        let warnings = crate::model::preflight::check(s, &lib);
        ok(json!({"count": warnings.len(), "warnings": warnings, "time": crate::model::preflight::job_time(s, &lib)}))
    }

    #[tool(description = "The document's machine, laser module and material, the material library's settings per operation (null where the library has none), and per layer the setting the laser uses: the preset for the layer's op with the layer's own power/speed/passes on top (null when neither gives them).")]
    fn get_laser_setup(&self) -> ToolResult {
        ok(setup(&self.doc.lock().s))
    }

    #[tool(description = "Choose the document's machine, laser module and/or material (ids from list_machines/list_materials). use_work_area also sets the material size to the machine's work area. One undo step.")]
    fn set_laser_setup(&self, Parameters(p): Parameters<LaserSetup>) -> ToolResult {
        let lib = library::get().clone();
        self.with(|d| {
            let mut s = d.s.clone();
            if let Some(m) = p.machine {
                s.laser = None;
                s.machine = (!m.is_empty()).then_some(m);
            }
            let machine = match s.machine.as_deref() {
                Some(id) => match lib.machine(id) {
                    Some(m) => Some(m),
                    None => return fail(format!("no machine with id {id}; see list_machines")),
                },
                None => None,
            };
            if let Some(l) = p.laser {
                s.laser = (!l.is_empty()).then_some(l);
            }
            if let Some(m) = machine {
                match &s.laser {
                    Some(l) if m.laser(l).is_none() => return fail(format!("{} has no laser module {l}", m.name)),
                    None => s.laser = m.lasers.first().map(|l| l.id.clone()),
                    _ => {}
                }
            }
            if let Some(m) = p.material {
                s.material = (!m.is_empty()).then_some(m);
            }
            if let Some(id) = s.material.as_deref().filter(|id| lib.material(id).is_none()) {
                return fail(format!("no material with id {id}; see list_materials"));
            }
            if p.use_work_area {
                let Some(m) = machine else { return fail("use_work_area needs a machine") };
                [s.width, s.height] = m.area(s.laser.as_deref());
            }
            d.checkpoint();
            d.s = s;
            ok(setup(&d.s))
        })
    }

    #[tool(description = "Add a machine or replace the one with the same id. Saved in the user's library.")]
    fn save_machine(&self, Parameters(p): Parameters<SaveMachine>) -> ToolResult {
        let m = p.machine;
        match library::update(|lib| {
            lib.put_machine(m.clone());
            Ok(())
        }) {
            Ok(()) => ok(json!(m)),
            Err(e) => fail(e),
        }
    }

    #[tool(description = "Give a material a texture for the 3D view: a picture of its surface (image) and/or a bump map (bump: greyscale, light = high) for grain, covering size [w, h] mm on the sheet and repeating beyond (tiling: mirror mirrors every other copy, so they meet without a seam), and/or a side picture of a cut edge for the walls (side, top face at the top, its height the thickness, repeating every side_length mm). Engraving and scores darken it as the burn colour darkens the plain sheet; the cut walls keep their colour. The files are kept in Scriber's textures folder (and travel with library exports). \"\" removes a picture; with neither left the texture goes. Returns the material.")]
    fn set_material_texture(&self, Parameters(p): Parameters<SetMaterialTexture>) -> ToolResult {
        use crate::library::textures::{self, Texture};
        let keep = |path: &Option<String>| -> Result<Option<Option<String>>, String> {
            match path.as_deref() {
                None => Ok(None),
                Some("") => Ok(Some(None)),
                Some(f) => textures::add(std::path::Path::new(f)).map(|n| Some(Some(n))),
            }
        };
        let (image, bump, side) = match (keep(&p.image), keep(&p.bump), keep(&p.side)) {
            (Ok(i), Ok(b), Ok(s)) => (i, b, s),
            (Err(e), _, _) | (_, Err(e), _) | (_, _, Err(e)) => return fail(e),
        };
        if p.size.is_some_and(|s| !(s[0] > 0.0 && s[1] > 0.0 && s[0].is_finite() && s[1].is_finite())) {
            return fail("size is [width, height] in mm, both more than 0");
        }
        let r = library::update(|lib| {
            let mut m = lib.material(&p.material).cloned().ok_or(format!("no material with id {}", p.material))?;
            let mut t = match (m.texture.take(), p.size) {
                (Some(t), _) => t,
                (None, Some(size)) => Texture { image: None, bump: None, size, bump_strength: 0.5, tiling: Default::default(), side: None, side_length: 50.0 },
                (None, None) => return Err("give size: the mm the texture covers on the sheet".into()),
            };
            if let Some(i) = image {
                t.image = i;
            }
            if let Some(b) = bump {
                t.bump = b;
            }
            if let Some(s) = side {
                t.side = s;
            }
            t.side_length = p.side_length.filter(|l| *l > 0.0).unwrap_or(t.side_length);
            t.size = p.size.unwrap_or(t.size);
            t.bump_strength = p.bump_strength.unwrap_or(t.bump_strength).clamp(0.0, 1.0);
            t.tiling = p.tiling.unwrap_or(t.tiling);
            m.texture = (t.image.is_some() || t.bump.is_some() || t.side.is_some()).then_some(t);
            lib.put_material(m.clone());
            Ok(m)
        });
        match r {
            Ok(m) => ok(json!(m)),
            Err(e) => fail(e),
        }
    }

    #[tool(description = "Add a material (no id: name and thickness needed) or change an existing one's name, thickness, category, notes, color (the sheet colour in the laser preview, [r, g, b]; [] clears it) or burn_colour (the colour a full burn leaves in the preview, [r, g, b]; [] clears it). Returns it with its id.")]
    fn save_material(&self, Parameters(p): Parameters<SaveMaterial>) -> ToolResult {
        let r = library::update(|lib| {
            let mut m = match &p.id {
                Some(id) => lib.material(id).cloned().ok_or(format!("no material with id {id}"))?,
                None => {
                    let name = p.name.clone().ok_or("a new material needs a name")?;
                    let thickness = p.thickness.ok_or("a new material needs a thickness")?;
                    Material { id: lib.new_id(&name), name, category: Category::Other, thickness, notes: String::new(), source: String::new(), color: None, burn_colour: None, settings: Vec::new(), texture: None }
                }
            };
            m.name = p.name.unwrap_or(m.name);
            m.thickness = p.thickness.unwrap_or(m.thickness);
            m.category = p.category.unwrap_or(m.category);
            m.notes = p.notes.unwrap_or(m.notes);
            let rgb = |c: Vec<u8>, what: &str| match c[..] {
                [] => Ok(None),
                [r, g, b] => Ok(Some([r, g, b])),
                _ => Err(format!("{what} is [r, g, b], or [] to clear it")),
            };
            if let Some(c) = p.color {
                m.color = rgb(c, "color")?;
            }
            if let Some(c) = p.burn_colour {
                m.burn_colour = rgb(c, "burn_colour")?;
            }
            lib.put_material(m.clone());
            Ok(m)
        });
        match r {
            Ok(m) => ok(json!(m)),
            Err(e) => fail(e),
        }
    }

    #[tool(description = "Add or replace a material's setting for one machine, laser module and operation (cut, score, engrave; the old \"fill\" means engrave): power 0-100 %, speed mm/s, passes; for engrave also line_interval and bidirectional; optional preview_opacity 0-1, how dark the burn looks in the laser preview (missing = worked out from power, speed, passes and lines per cm). line_interval is the distance between engraved lines in mm; people think in lines per cm, so convert: line_interval = 10 / lines per cm (100 lines/cm = 0.1 mm), and report it back as lines per cm.")]
    fn set_material_setting(&self, Parameters(p): Parameters<SetMaterialSetting>) -> ToolResult {
        let r = library::update(|lib| {
            let machine = lib.machine(&p.setting.machine).ok_or(format!("no machine with id {}", p.setting.machine))?;
            if machine.laser(&p.setting.laser).is_none() {
                return Err(format!("{} has no laser module {}", machine.name, p.setting.laser));
            }
            p.setting.check()?;
            let m = lib.material_mut(&p.material).ok_or(format!("no material with id {}", p.material))?;
            m.put(p.setting);
            Ok(m.clone())
        });
        match r {
            Ok(m) => ok(json!(m)),
            Err(e) => fail(e),
        }
    }

    #[tool(description = "Delete a material and all its settings from the user's library. This cannot be undone: ask the person first. Materials from a subscribed library source are read-only and refused. Returns what was removed.")]
    fn delete_material(&self, Parameters(p): Parameters<DeleteMaterial>) -> ToolResult {
        match library::update(|lib| lib.delete_material(&p.id)) {
            Ok(m) => ok(json!({"removed": format!("material \"{}\" ({}) with {} settings", m.name, m.id, m.settings.len())})),
            Err(e) => fail(e),
        }
    }

    #[tool(description = "Delete one profile of a material's setting: material, machine, laser, operation (cut, score, engrave) and name (\"\" or missing = the default profile). Other profiles stay. This cannot be undone: ask the person first. Materials from a subscribed library source are read-only and refused. Returns what was removed.")]
    fn delete_material_setting(&self, Parameters(p): Parameters<DeleteMaterialSetting>) -> ToolResult {
        match library::update(|lib| lib.delete_setting(&p.material, &p.machine, &p.laser, p.operation, &p.name)) {
            Ok(s) => {
                let profile = if s.name.is_empty() { "default".to_string() } else { format!("\"{}\"", s.name) };
                ok(json!({"removed": format!("{profile} {} profile of {} for {} / {} ({})", s.operation.label().to_lowercase(), p.material, s.machine, s.laser, s.hint())}))
            }
            Err(e) => fail(e),
        }
    }

    #[tool(description = "Delete a machine from the user's library. Refused while materials still have settings for it (they are listed) unless force: true, which keeps those settings unused. A built-in machine stays deleted until restore_machine brings it back; machines from a subscribed library source are read-only and refused. Deleting cannot be undone: ask the person first. Returns what was removed.")]
    fn delete_machine(&self, Parameters(p): Parameters<DeleteMachine>) -> ToolResult {
        let builtin = library::get().is_builtin_machine(&p.id);
        match library::update(|lib| lib.delete_machine(&p.id, p.force)) {
            Ok((m, kept)) => {
                let mut out = json!({"removed": format!("machine \"{}\" ({})", m.name, m.id)});
                if builtin {
                    out["note"] = format!("{} is built into Scriber; it stays deleted until restore_machine {{id: \"{}\"}} brings it back", m.name, m.id).into();
                }
                if !kept.is_empty() {
                    out["settings_kept_in"] = json!(kept);
                }
                ok(out)
            }
            Err(e) => fail(e),
        }
    }

    #[tool(description = "Bring back a built-in machine that was deleted (delete_machine or the library window). Returns it.")]
    fn restore_machine(&self, Parameters(p): Parameters<RestoreMachine>) -> ToolResult {
        match library::update(|lib| lib.restore_machine(&p.id)) {
            Ok(m) => ok(json!(m)),
            Err(e) => fail(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Document, Workspace};
    use rmcp::model::CallToolResult;
    use std::sync::Arc;

    fn call(r: ToolResult) -> (bool, Value) {
        let r: CallToolResult = r.unwrap();
        let t = r.content[0].as_text().unwrap().text.clone();
        (r.is_error == Some(true), serde_json::from_str(&t).unwrap_or(Value::String(t)))
    }

    fn args<T: serde::de::DeserializeOwned>(v: Value) -> Parameters<T> {
        Parameters(serde_json::from_value(v).unwrap())
    }

    #[test]
    fn delete_material_and_profile() {
        let s = Server::new(Workspace::new(Document::new(100.0, 100.0)), Arc::new(|| {}));
        let (_, m) = call(s.save_material(args(json!({"name": "MDF delete test", "thickness": 3}))));
        let id = m["id"].as_str().unwrap().to_string();
        for name in ["", "Fast"] {
            let set = json!({"material": id, "machine": "xtool-m2", "laser": "diode-10w", "operation": "cut", "name": name, "power": 100, "speed": 5});
            assert!(!call(s.set_material_setting(args(set))).0);
        }
        let del = json!({"material": id, "machine": "xtool-m2", "laser": "diode-10w", "operation": "cut", "name": "Fast"});
        let (err, out) = call(s.delete_material_setting(args(del.clone())));
        assert!(!err && out["removed"].as_str().unwrap().contains("\"Fast\" cut profile"), "{out}");
        let left = library::get().material(&id).unwrap().settings.clone();
        assert_eq!((left.len(), left[0].name.as_str()), (1, ""), "only the named profile goes");
        assert!(call(s.delete_material_setting(args(del))).0, "it is gone");

        let (err, out) = call(s.delete_material(args(json!({"id": id}))));
        assert!(!err && out["removed"].as_str().unwrap().contains("MDF delete test"), "{out}");
        assert!(library::get().material(&id).is_none());
        assert!(call(s.delete_material(args(json!({"id": id})))).0);
    }
}
