//! pack_plugin.rs — CLI tool to build encrypted/compressed `.sfp` single-file plugins
//!
//! Usage:
//!   pack_plugin --dir <plugin_src_dir> <output.sfp>
//!   pack_plugin <manifest.json> <output.sfp> [secrets.json]

use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use sonicflame_newplayer_lib::plugins::{pack_sfp_bundle, PluginManifest, SfpPluginBundle};

fn collect_wasm_from_dir(dir: &Path) -> Option<Vec<u8>> {
    let direct = dir.join("plugin.wasm");
    if direct.exists() {
        return fs::read(direct).ok();
    }
    let release_dir = dir.join("target").join("wasm32-unknown-unknown").join("release");
    if let Ok(entries) = fs::read_dir(release_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file()
                && p.extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.eq_ignore_ascii_case("wasm"))
                    .unwrap_or(false)
            {
                if let Ok(bytes) = fs::read(&p) {
                    return Some(bytes);
                }
            }
        }
    }
    None
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 3 {
        eprintln!("Usage:\n  pack_plugin --dir <plugin_dir> <output.sfp>\n  pack_plugin <manifest.json> <output.sfp> [secrets.json]");
        std::process::exit(1);
    }

    let bundle = if args[1] == "--dir" {
        if args.len() < 4 {
            eprintln!("Usage: pack_plugin --dir <plugin_dir> <output.sfp>");
            std::process::exit(1);
        }
        let dir = PathBuf::from(&args[2]);
        let manifest_path = dir.join("manifest.json");
        let manifest_raw = fs::read_to_string(&manifest_path)
            .unwrap_or_else(|e| panic!("Failed to read {:?}: {}", manifest_path, e));
        let manifest: PluginManifest = serde_json::from_str(&manifest_raw)
            .unwrap_or_else(|e| panic!("Invalid manifest JSON: {}", e));

        let secrets_path = dir.join("secrets.json");
        let secrets: HashMap<String, String> = if secrets_path.exists() {
            let s_raw = fs::read_to_string(&secrets_path)
                .unwrap_or_else(|e| panic!("Failed to read {:?}: {}", secrets_path, e));
            serde_json::from_str(&s_raw)
                .unwrap_or_else(|e| panic!("Invalid secrets JSON: {}", e))
        } else {
            HashMap::new()
        };

        let mut assets = HashMap::new();
        if let Some(wasm) = collect_wasm_from_dir(&dir) {
            assets.insert("plugin.wasm".to_string(), wasm);
        }
        for name in ["ui.html", "ui.css", "ui.js"] {
            let p = dir.join(name);
            if p.exists() {
                let bytes = fs::read(&p)
                    .unwrap_or_else(|e| panic!("Failed to read {:?}: {}", p, e));
                assets.insert(name.to_string(), bytes);
            }
        }

        SfpPluginBundle {
            manifest,
            secrets,
            assets,
        }
    } else {
        let manifest_path = PathBuf::from(&args[1]);
        let secrets_path = args.get(3).map(PathBuf::from);
        let manifest_raw = fs::read_to_string(&manifest_path)
            .unwrap_or_else(|e| panic!("Failed to read {:?}: {}", manifest_path, e));
        let manifest: PluginManifest = serde_json::from_str(&manifest_raw)
            .unwrap_or_else(|e| panic!("Invalid manifest JSON: {}", e));

        let secrets: HashMap<String, String> = match secrets_path {
            Some(sp) if sp.exists() => {
                let s_raw = fs::read_to_string(&sp)
                    .unwrap_or_else(|e| panic!("Failed to read {:?}: {}", sp, e));
                serde_json::from_str(&s_raw)
                    .unwrap_or_else(|e| panic!("Invalid secrets JSON: {}", e))
            }
            _ => HashMap::new(),
        };

        SfpPluginBundle {
            manifest,
            secrets,
            assets: HashMap::new(),
        }
    };

    let output_path = if args[1] == "--dir" {
        PathBuf::from(&args[3])
    } else {
        PathBuf::from(&args[2])
    };

    let packed = pack_sfp_bundle(&bundle).expect("Failed to pack .sfp bundle");
    if let Some(parent) = output_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    fs::write(&output_path, &packed)
        .unwrap_or_else(|e| panic!("Failed to write {:?}: {}", output_path, e));

    println!("Packed {} bytes -> {}", packed.len(), output_path.display());
}
