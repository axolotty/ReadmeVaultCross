use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::{Emitter, Manager};

/// Returns the base data directory for the app.
fn data_dir(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_data_dir()
        .map_err(|e| format!("Cannot resolve app data dir: {e}"))
}

/// Returns path to projects.json
fn projects_file(base: &PathBuf) -> PathBuf {
    base.join("projects.json")
}

/// Vérifie qu'un identifiant de projet est utilisable comme nom de fichier.
///
/// Les identifiants sont des UUID produits par `crypto.randomUUID()`, mais ils
/// arrivent ici depuis la webview, qui affiche du Markdown venu de dépôts
/// arbitraires : on ne peut pas la considérer comme digne de confiance. Sans ce
/// filtre, un `id` valant `../../../quelque-chose` sortait du dossier de données
/// et écrasait un fichier ailleurs sur le disque.
///
/// On n'accepte donc que des caractères qui ne peuvent pas changer de dossier :
/// ni séparateur, ni `..`, ni chemin absolu.
fn check_id(id: &str) -> Result<(), String> {
    let valide = !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if valide {
        Ok(())
    } else {
        Err(format!("Invalid project id: {id}"))
    }
}

/// Returns path to readmes/<id>.md
///
/// L'identifiant est validé au préalable : voir [`check_id`].
fn readme_file(base: &PathBuf, id: &str) -> Result<PathBuf, String> {
    check_id(id)?;
    Ok(base.join("readmes").join(format!("{id}.md")))
}

/// L'URL est-elle sûre à confier au navigateur du système ?
///
/// `open::that` transmet la chaîne au gestionnaire de l'OS, qui ne se limite pas
/// au web : selon la plateforme, un `file:`, un chemin local ou un schéma exotique
/// peut lancer un programme. On s'en tient donc à http(s), et on refuse les
/// caractères de contrôle, qui servent à masquer la vraie cible.
fn is_safe_web_url(url: &str) -> bool {
    let minuscule = url.to_ascii_lowercase();
    (minuscule.starts_with("http://") || minuscule.starts_with("https://"))
        && !url.chars().any(|c| c.is_control())
}

// ── Commands ─────────────────────────────────────────────────────────────────

/// Load all project metadata and all readme contents from disk.
/// Returns: { projects: [...metadata], readmes: { id: content } }
#[tauri::command]
fn load_projects(
    app: tauri::AppHandle,
) -> Result<serde_json::Value, String> {
    let base = data_dir(&app)?;
    let proj_file = projects_file(&base);
    let readmes_dir = base.join("readmes");

    // Read metadata array
    let projects: Vec<serde_json::Value> = if proj_file.exists() {
        let raw = fs::read_to_string(&proj_file)
            .map_err(|e| format!("Cannot read projects.json: {e}"))?;
        serde_json::from_str(&raw)
            .map_err(|e| format!("Cannot parse projects.json: {e}"))?
    } else {
        Vec::new()
    };

    // Read readme files
    let mut readmes: HashMap<String, String> = HashMap::new();
    if readmes_dir.exists() {
        for entry in fs::read_dir(&readmes_dir)
            .map_err(|e| format!("Cannot read readmes dir: {e}"))?
        {
            if let Ok(entry) = entry {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) == Some("md") {
                    if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                        if let Ok(content) = fs::read_to_string(&path) {
                            readmes.insert(stem.to_string(), content);
                        }
                    }
                }
            }
        }
    }

    Ok(serde_json::json!({
        "projects": projects,
        "readmes": readmes
    }))
}

/// Save metadata array and all readme contents to disk.
#[tauri::command]
fn save_projects(
    app: tauri::AppHandle,
    metadata: serde_json::Value,
    readmes: HashMap<String, String>,
) -> Result<(), String> {
    let base = data_dir(&app)?;
    let readmes_dir = base.join("readmes");

    // Ensure directories exist
    fs::create_dir_all(&base)
        .map_err(|e| format!("Cannot create data dir: {e}"))?;
    fs::create_dir_all(&readmes_dir)
        .map_err(|e| format!("Cannot create readmes dir: {e}"))?;

    // Write metadata
    let json = serde_json::to_string_pretty(&metadata)
        .map_err(|e| format!("Cannot serialize projects: {e}"))?;
    fs::write(projects_file(&base), json)
        .map_err(|e| format!("Cannot write projects.json: {e}"))?;

    // Write each readme file
    for (id, content) in &readmes {
        let path = readme_file(&base, id)?;
        fs::write(path, content).map_err(|e| format!("Cannot write readme {id}: {e}"))?;
    }

    Ok(())
}

/// Delete a single readme file.
#[tauri::command]
fn delete_readme(app: tauri::AppHandle, id: String) -> Result<(), String> {
    let base = data_dir(&app)?;
    let path = readme_file(&base, &id)?;
    if path.exists() {
        fs::remove_file(&path)
            .map_err(|e| format!("Cannot delete readme {id}: {e}"))?;
    }
    Ok(())
}

/// Open a URL in the system default browser.
///
/// Refuse tout ce qui n'est pas une adresse web : voir [`is_safe_web_url`].
#[tauri::command]
fn open_url(url: String) -> Result<(), String> {
    if !is_safe_web_url(&url) {
        return Err(format!("Refused non-web URL: {url}"));
    }
    open::that(&url).map_err(|e| format!("Cannot open URL: {e}"))
}

// ── Menu ──────────────────────────────────────────────────────────────────────

fn build_menu(app: &tauri::AppHandle) -> Result<Menu<tauri::Wry>, tauri::Error> {
    // Menu application (premier menu = nom de l'app sur macOS)
    let app_menu = Submenu::with_items(
        app,
        "ReadmeVault",
        true,
        &[
            &MenuItem::with_id(app, "about", "À propos de ReadmeVault", true, None::<&str>)?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::hide(app, None)?,
            &PredefinedMenuItem::hide_others(app, None)?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::quit(app, Some("Quitter ReadmeVault"))?,
        ],
    )?;

    let fichier = Submenu::with_items(
        app,
        "Fichier",
        true,
        &[
            &MenuItem::with_id(app, "new_project", "Nouveau projet", true, Some("CmdOrCtrl+N"))?,
            &PredefinedMenuItem::separator(app)?,
            &MenuItem::with_id(app, "import_github", "Importer depuis GitHub…", true, Some("CmdOrCtrl+I"))?,
            &MenuItem::with_id(app, "import_bulk", "Importer en masse depuis GitHub…", true, None::<&str>)?,
            &MenuItem::with_id(app, "import_file", "Ouvrir un fichier .md…", true, Some("CmdOrCtrl+O"))?,
        ],
    )?;

    let edition = Submenu::with_items(
        app,
        "Édition",
        true,
        &[
            &PredefinedMenuItem::undo(app, Some("Annuler"))?,
            &PredefinedMenuItem::redo(app, Some("Rétablir"))?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::cut(app, Some("Couper"))?,
            &PredefinedMenuItem::copy(app, Some("Copier"))?,
            &PredefinedMenuItem::paste(app, Some("Coller"))?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::select_all(app, Some("Tout sélectionner"))?,
        ],
    )?;

    let aide = Submenu::with_items(
        app,
        "Aide",
        true,
        &[
            &MenuItem::with_id(app, "help", "Aide ReadmeVault", true, Some("CmdOrCtrl+/"))?,
            &PredefinedMenuItem::separator(app)?,
            &MenuItem::with_id(app, "check_update", "Rechercher des mises à jour…", true, None::<&str>)?,
        ],
    )?;

    Menu::with_items(app, &[&app_menu, &fichier, &edition, &aide])
}

// ── App entry point ───────────────────────────────────────────────────────────

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .setup(|app| {
            let menu = build_menu(app.handle())?;
            app.set_menu(menu)?;
            Ok(())
        })
        .on_menu_event(|app, event| match event.id().as_ref() {
            "new_project" => {
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.emit("menu:new-project", ());
                }
            }
            "import_github" => {
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.emit("menu:import-github", ());
                }
            }
            "import_file" => {
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.emit("menu:import-file", ());
                }
            }
            "import_bulk" => {
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.emit("menu:import-bulk", ());
                }
            }
            "about" => {
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.emit("menu:about", ());
                }
            }
            "help" => {
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.emit("menu:help", ());
                }
            }
            "check_update" => {
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.emit("menu:check-update", ());
                }
            }
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![
            load_projects,
            save_projects,
            delete_readme,
            open_url,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepte_un_uuid_normal() {
        // La forme que produit `crypto.randomUUID()` côté interface.
        assert!(check_id("f81d4fae-7dec-11d0-a765-00a0c91e6bf6").is_ok());
        assert!(check_id("abc_123-XYZ").is_ok());
    }

    #[test]
    fn refuse_tout_ce_qui_change_de_dossier() {
        // Le cœur du correctif : chacune de ces valeurs faisait sortir
        // l'écriture du dossier de données de l'application.
        for piege in [
            "../../../evade",
            "..",
            "sous/dossier",
            "sous\\dossier",
            "/absolu",
            "C:\\Windows\\System32\\truc",
            "avec espace",
            "",
        ] {
            assert!(check_id(piege).is_err(), "aurait dû être refusé : {piege}");
        }
    }

    #[test]
    fn un_identifiant_valide_reste_dans_le_dossier_des_readmes() {
        let base = PathBuf::from("/data");
        let chemin = readme_file(&base, "abc-123").expect("identifiant valide");
        assert_eq!(chemin, PathBuf::from("/data/readmes/abc-123.md"));
    }

    #[test]
    fn un_identifiant_piege_ne_produit_aucun_chemin() {
        let base = PathBuf::from("/data");
        assert!(readme_file(&base, "../../../evade").is_err());
    }

    #[test]
    fn nautorise_que_les_adresses_web() {
        assert!(is_safe_web_url("https://github.com/axolotty/ReadmeVaultCross"));
        assert!(is_safe_web_url("http://localhost:1420"));
        assert!(is_safe_web_url("HTTPS://EXEMPLE.FR"));
    }

    #[test]
    fn refuse_les_schemas_qui_lancent_autre_chose_quun_navigateur() {
        for piege in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "data:text/html,<script>alert(1)</script>",
            "smb://serveur/partage",
            "/usr/bin/xcalc",
            "C:\\Windows\\System32\\calc.exe",
            "",
            // Un saut de ligne sert à masquer la vraie cible dans un journal
            // ou une boîte de dialogue.
            "https://exemple.fr\n\rmalveillant",
        ] {
            assert!(!is_safe_web_url(piege), "aurait dû être refusé : {piege}");
        }
    }
}
