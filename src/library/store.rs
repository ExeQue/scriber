//! The library file: `<config>/scriber/library.json` (or `$SCRIBER_LIBRARY`). It holds only what the user
//! added or changed; unchanged built-ins always come fresh from the app, so fixes to them reach the user.

use super::{Base, Library, Machine, Material, builtin_machines};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Bump when the file changes in a way older versions cannot read.
pub const VERSION: u32 = 1;

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct LibraryFile {
    #[serde(default)]
    pub version: u32,
    #[serde(default)]
    pub machines: Vec<Machine>,
    #[serde(default)]
    pub materials: Vec<Material>,
    #[serde(default)]
    pub removed_machines: Vec<String>,
    #[serde(default)]
    pub removed_materials: Vec<String>,
}

pub fn path() -> PathBuf {
    match std::env::var_os("SCRIBER_LIBRARY") {
        Some(p) => p.into(),
        None => super::sources::config_dir().join("library.json"),
    }
}

/// Built-ins (minus the deleted ones) with the user's machines and materials on top; the user's win.
pub fn merged(file: LibraryFile) -> Library {
    merged_with(file, Base::builtin())
}

/// The base (built-ins < sources) minus the deleted ones, with the user's machines and materials on top.
pub fn merged_with(file: LibraryFile, base: Base) -> Library {
    fn layer<T: Clone>(base: &[(super::Origin, T)], user: Vec<T>, removed: &[String], id: fn(&T) -> &String) -> Vec<T> {
        let mut out: Vec<T> = base.iter().map(|(_, b)| b).filter(|b| !removed.contains(id(b))).cloned().collect();
        for u in user {
            super::put(&mut out, u, id);
        }
        out
    }
    Library {
        machines: layer(&base.machines, file.machines, &file.removed_machines, |m| &m.id),
        materials: layer(&base.materials, file.materials, &file.removed_materials, |m| &m.id),
        removed_machines: file.removed_machines,
        removed_materials: file.removed_materials,
        base,
    }
}

/// The same user part on a new base (sources changed).
pub fn rebase(lib: &Library, base: Base) -> Library {
    merged_with(user_part(lib), base)
}

/// What goes into the file: everything that is not an unchanged built-in or source item.
pub fn user_part(lib: &Library) -> LibraryFile {
    fn unchanged<T: PartialEq>(base: &[(super::Origin, T)], x: &T) -> bool {
        base.iter().any(|(_, b)| b == x)
    }
    LibraryFile {
        version: VERSION,
        machines: lib.machines.iter().filter(|m| !unchanged(&lib.base.machines, *m)).cloned().collect(),
        materials: lib.materials.iter().filter(|m| !unchanged(&lib.base.materials, *m)).cloned().collect(),
        removed_machines: lib.removed_machines.clone(),
        removed_materials: lib.removed_materials.clone(),
    }
}

/// Load the library; a missing file means just the built-ins.
pub fn load(path: &Path) -> anyhow::Result<Library> {
    let mut file: LibraryFile = match std::fs::read_to_string(path) {
        Ok(json) => serde_json::from_str(&json)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => LibraryFile::default(),
        Err(e) => return Err(e.into()),
    };
    anyhow::ensure!(file.version <= VERSION, "the library was saved by a newer Scriber (version {}); please update", file.version);
    migrate_engrave(&mut file);
    fill_from_builtins(&mut file);
    Ok(merged_with(file, super::sources::base()))
}

/// Edited built-in machines saved before the xTool ids or the image modes existed get them from the built-in.
fn fill_from_builtins(file: &mut LibraryFile) {
    let builtin = builtin_machines();
    for m in &mut file.machines {
        let Some(b) = builtin.iter().find(|b| b.id == m.id) else { continue };
        if m.xtool.is_none() {
            m.xtool = b.xtool.clone();
        }
        if m.image_modes.is_none() {
            m.image_modes = b.image_modes.clone();
        }
        for l in m.lasers.iter_mut().filter(|l| l.xtool_laser.is_none()) {
            l.xtool_laser = b.laser(&l.id).and_then(|bl| bl.xtool_laser.clone());
        }
    }
}

/// "engrave" (line) and "fill" both read as Engrave now; drop the duplicates that leaves.
fn migrate_engrave(file: &mut LibraryFile) {
    file.materials.iter_mut().for_each(Material::merge_old_engrave);
    for laser in file.machines.iter_mut().flat_map(|m| &mut m.lasers) {
        let mut seen = Vec::new();
        laser.ops.retain(|op| !seen.contains(op) && {
            seen.push(*op);
            true
        });
    }
}

/// Like `load`, but a broken file is copied aside (`library.json.broken`) instead of being overwritten later.
pub fn load_or_backup(path: &Path) -> Library {
    load(path).unwrap_or_else(|e| {
        eprintln!("scriber: could not read {}: {e}; using the built-in machines and materials", path.display());
        let _ = std::fs::copy(path, path.with_extension("json.broken"));
        merged(LibraryFile::default())
    })
}

/// Write-then-rename, so a crash never leaves a half-written library.
pub fn save(lib: &Library, path: &Path) -> anyhow::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_string_pretty(&user_part(lib))?)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::{Laser, LaserKind, Operation, Setting};

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("scriber-lib-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("library.json")
    }

    fn k40() -> Machine {
        let laser = Laser { id: "co2".into(), name: "CO2 tube".into(), kind: LaserKind::Co2, power_w: 40.0, ops: Operation::ALL.to_vec(), area: None, xtool_laser: None };
        Machine { id: "k40".into(), name: "K40".into(), vendor: String::new(), model: String::new(), width: 300.0, height: 200.0, lasers: vec![laser], notes: String::new(), source: String::new(), xtool: None, image_modes: None }
    }

    #[test]
    fn round_trip_and_atomic_save() {
        let path = temp("rt");
        let mut lib = merged(LibraryFile::default());
        lib.put_machine(k40());
        let mut oak = Material { id: "oak".into(), name: "Oak 4 mm".into(), category: crate::library::Category::Wood, thickness: 4.0, notes: "smoky".into(), source: String::new(), color: None, burn_colour: None, settings: vec![], texture: None };
        let fill = Setting { power: 30.0, speed: 200.0, bidirectional: Some(true), ..Setting::new("k40", "co2", Operation::Engrave) };
        oak.put(fill.clone());
        oak.put(Setting { power: 35.0, ..fill });
        assert_eq!(oak.settings.len(), 1, "same machine, laser and operation replaces");
        lib.put_material(oak);
        save(&lib, &path).unwrap();
        assert!(!path.with_extension("json.tmp").exists(), "the temp file is renamed away");
        assert_eq!(load(&path).unwrap(), lib);
        // Only the user's part is stored.
        let file: LibraryFile = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!((file.version, file.machines.len(), file.materials.len()), (VERSION, 1, 1));
        std::fs::remove_dir_all(path.parent().unwrap()).ok();
    }

    #[test]
    fn user_edits_win_over_builtins() {
        let path = temp("merge");
        let mut lib = load(&path).unwrap();
        assert!(lib.machine("xtool-m2").is_some(), "a missing file gives the built-ins");
        let mut m2 = lib.machine("xtool-m2").unwrap().clone();
        m2.notes = "mine".into();
        lib.put_machine(m2);
        lib.remove_material("black-acrylic-3mm");
        save(&lib, &path).unwrap();
        let back = load(&path).unwrap();
        assert_eq!(back.machine("xtool-m2").unwrap().notes, "mine");
        assert!(back.material("black-acrylic-3mm").is_none(), "deleted built-ins stay deleted");
        assert!(back.material("basswood-plywood-3mm").is_some());
        assert_eq!(back.machines.len(), builtin_machines().len(), "an edited built-in is not listed twice");
        std::fs::remove_dir_all(path.parent().unwrap()).ok();
    }

    #[test]
    fn edited_m2_from_before_xtool_ids_and_image_modes_gets_them() {
        let path = temp("xtool-ids");
        let mut m2 = builtin_machines().into_iter().find(|m| m.id == "xtool-m2").unwrap();
        m2.xtool = None;
        m2.image_modes = None;
        m2.lasers.iter_mut().for_each(|l| l.xtool_laser = None);
        m2.notes = "mine".into();
        let file = serde_json::json!({"version": 1, "machines": [m2]});
        std::fs::write(&path, file.to_string()).unwrap();
        let back = load(&path).unwrap();
        let m = back.machine("xtool-m2").unwrap();
        assert_eq!((m.notes.as_str(), m.xtool_device(), m.lasers[3].xtool_laser.as_deref()), ("mine", Some("JS002"), Some("laser_red_3W")));
        assert_eq!(m.image_modes().len(), 8, "the built-in's image modes");
        std::fs::remove_dir_all(path.parent().unwrap()).ok();
    }

    #[test]
    fn old_engrave_and_fill_merge_into_engrave() {
        let path = temp("old-ops");
        std::fs::write(
            &path,
            r#"{"version": 1,
                "machines": [{"id": "k40", "name": "K40", "width": 300, "height": 200,
                    "lasers": [{"id": "co2", "name": "CO2", "kind": "co2", "power_w": 40, "ops": ["cut", "engrave", "fill"]}]}],
                "materials": [{"id": "oak", "name": "Oak", "thickness": 4, "settings": [
                    {"machine": "k40", "laser": "co2", "operation": "fill", "power": 30, "speed": 200, "line_interval": 0.1},
                    {"machine": "k40", "laser": "co2", "operation": "engrave", "power": 20, "speed": 50},
                    {"machine": "k40", "laser": "co2", "operation": "cut", "power": 90, "speed": 5}]}]}"#,
        )
        .unwrap();
        let lib = load(&path).unwrap();
        assert_eq!(lib.machine("k40").unwrap().lasers[0].ops, [Operation::Cut, Operation::Engrave]);
        let oak = lib.material("oak").unwrap();
        assert_eq!(oak.settings.len(), 2);
        let engrave = oak.setting("k40", None, Operation::Engrave).unwrap();
        assert_eq!((engrave.power, engrave.line_interval), (30.0, Some(0.1)), "the old fill setting wins");
        std::fs::remove_dir_all(path.parent().unwrap()).ok();
    }

    #[test]
    fn newer_file_is_refused() {
        let path = temp("newer");
        std::fs::write(&path, r#"{"version": 99}"#).unwrap();
        assert!(load(&path).is_err());
        std::fs::remove_dir_all(path.parent().unwrap()).ok();
    }
}
