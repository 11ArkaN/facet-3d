#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct FileAssocStatus {
    pub supported: bool,
    pub registered: bool,
    pub exe_path: String,
    pub registered_command: Option<String>,
    pub user_choice_prog_id: Option<String>,
    pub matches_current_exe: bool,
}

#[cfg(windows)]
mod imp {
    use super::FileAssocStatus;
    use std::path::PathBuf;
    use windows_sys::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};
    use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE};
    use winreg::RegKey;

    const PROG_ID_GLB: &str = "Facet.GLBModel";
    const PROG_ID_GLTF: &str = "Facet.GLTFModel";
    const PROG_ID_FBX: &str = "Facet.FBXModel";
    const APP_NAME: &str = "Facet 3D Viewer";
    const CAPABILITIES_PATH: &str = r"Software\Facet\Capabilities";

    fn current_exe_info() -> Result<(String, String), String> {
        let exe: PathBuf =
            std::env::current_exe().map_err(|e| format!("Failed to locate executable: {e}"))?;
        let exe_str = exe.to_string_lossy().to_string();
        let exe_name = exe
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "facet.exe".to_string());
        Ok((exe_str, exe_name))
    }

    fn notify_explorer() {
        unsafe {
            SHChangeNotify(
                SHCNE_ASSOCCHANGED as i32,
                SHCNF_IDLIST,
                std::ptr::null(),
                std::ptr::null(),
            );
        }
    }

    pub fn get_status() -> FileAssocStatus {
        let (exe_path, _) = match current_exe_info() {
            Ok(v) => v,
            Err(_) => {
                return FileAssocStatus {
                    supported: true,
                    registered: false,
                    exe_path: String::new(),
                    registered_command: None,
                    user_choice_prog_id: None,
                    matches_current_exe: false,
                }
            }
        };

        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let cmd_path = format!(r"Software\Classes\{PROG_ID_GLB}\shell\open\command");
        let registered_command = hkcu
            .open_subkey_with_flags(&cmd_path, KEY_READ)
            .ok()
            .and_then(|k| k.get_value::<String, _>("").ok());

        let glb_default = hkcu
            .open_subkey_with_flags(r"Software\Classes\.glb", KEY_READ)
            .ok()
            .and_then(|k| k.get_value::<String, _>("").ok());

        let fbx_default = hkcu
            .open_subkey_with_flags(r"Software\Classes\.fbx", KEY_READ)
            .ok()
            .and_then(|k| k.get_value::<String, _>("").ok());

        let user_choice_prog_id = hkcu
            .open_subkey_with_flags(
                r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\.glb\UserChoice",
                KEY_READ,
            )
            .ok()
            .and_then(|k| k.get_value::<String, _>("ProgId").ok());

        let expected_cmd = format!("\"{exe_path}\" \"%1\"");
        let matches_current_exe = registered_command
            .as_deref()
            .map(|c| c.eq_ignore_ascii_case(&expected_cmd))
            .unwrap_or(false);

        let ext_points_to_us = glb_default
            .as_deref()
            .map(|p| p.eq_ignore_ascii_case(PROG_ID_GLB))
            .unwrap_or(false)
            && fbx_default
                .as_deref()
                .map(|p| p.eq_ignore_ascii_case(PROG_ID_FBX))
                .unwrap_or(false);

        let user_choice_ok = match user_choice_prog_id.as_deref() {
            None => true,
            Some(p) => p.eq_ignore_ascii_case(PROG_ID_GLB),
        };

        let registered = matches_current_exe && ext_points_to_us && user_choice_ok;

        FileAssocStatus {
            supported: true,
            registered,
            exe_path,
            registered_command,
            user_choice_prog_id,
            matches_current_exe,
        }
    }

    pub fn register() -> Result<FileAssocStatus, String> {
        let (exe_path, exe_name) = current_exe_info()?;
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let open_cmd = format!("\"{exe_path}\" \"%1\"");
        let icon_val = format!("\"{exe_path}\",0");

        for (prog_id, friendly_type) in [
            (PROG_ID_GLB, "glTF Binary 3D Model"),
            (PROG_ID_GLTF, "glTF 3D Scene"),
            (PROG_ID_FBX, "Autodesk FBX 3D Model"),
        ] {
            let base = format!(r"Software\Classes\{prog_id}");
            let (prog_key, _) = hkcu
                .create_subkey(&base)
                .map_err(|e| format!("Failed creating {base}: {e}"))?;
            prog_key
                .set_value("", &friendly_type)
                .map_err(|e| format!("Registry write error: {e}"))?;
            prog_key
                .set_value("FriendlyTypeName", &friendly_type)
                .map_err(|e| format!("Registry write error: {e}"))?;

            let (icon_key, _) = hkcu
                .create_subkey(format!(r"{base}\DefaultIcon"))
                .map_err(|e| format!("Failed creating DefaultIcon: {e}"))?;
            icon_key
                .set_value("", &icon_val)
                .map_err(|e| format!("Registry write error: {e}"))?;

            let (open_key, _) = hkcu
                .create_subkey(format!(r"{base}\shell\open"))
                .map_err(|e| format!("Failed creating shell\\open: {e}"))?;
            open_key
                .set_value("", &"Open in Facet 3D")
                .map_err(|e| format!("Registry write error: {e}"))?;
            open_key
                .set_value("Icon", &icon_val)
                .map_err(|e| format!("Registry write error: {e}"))?;

            let (cmd_key, _) = hkcu
                .create_subkey(format!(r"{base}\shell\open\command"))
                .map_err(|e| format!("Failed creating shell\\open\\command: {e}"))?;
            cmd_key
                .set_value("", &open_cmd)
                .map_err(|e| format!("Registry write error: {e}"))?;
        }

        for (ext, prog_id, mime) in [
            (".glb", PROG_ID_GLB, "model/gltf-binary"),
            (".gltf", PROG_ID_GLTF, "model/gltf+json"),
            (".fbx", PROG_ID_FBX, "model/vnd.fbx"),
        ] {
            let ext_base = format!(r"Software\Classes\{ext}");
            let (ext_key, _) = hkcu
                .create_subkey(&ext_base)
                .map_err(|e| format!("Failed creating {ext_base}: {e}"))?;
            ext_key
                .set_value("", &prog_id)
                .map_err(|e| format!("Registry write error: {e}"))?;
            ext_key
                .set_value("Content Type", &mime)
                .map_err(|e| format!("Registry write error: {e}"))?;
            ext_key
                .set_value("PerceivedType", &"3d")
                .map_err(|e| format!("Registry write error: {e}"))?;

            let (owp_key, _) = hkcu
                .create_subkey(format!(r"{ext_base}\OpenWithProgids"))
                .map_err(|e| format!("Failed creating OpenWithProgids: {e}"))?;
            owp_key
                .set_value(prog_id, &"")
                .map_err(|e| format!("Registry write error: {e}"))?;
        }

        let app_base = format!(r"Software\Classes\Applications\{exe_name}");
        let (app_key, _) = hkcu
            .create_subkey(&app_base)
            .map_err(|e| format!("Failed creating {app_base}: {e}"))?;
        app_key
            .set_value("FriendlyAppName", &APP_NAME)
            .map_err(|e| format!("Registry write error: {e}"))?;

        let (app_icon, _) = hkcu
            .create_subkey(format!(r"{app_base}\DefaultIcon"))
            .map_err(|e| format!("Failed creating app DefaultIcon: {e}"))?;
        app_icon
            .set_value("", &icon_val)
            .map_err(|e| format!("Registry write error: {e}"))?;

        let (app_cmd, _) = hkcu
            .create_subkey(format!(r"{app_base}\shell\open\command"))
            .map_err(|e| format!("Failed creating app command: {e}"))?;
        app_cmd
            .set_value("", &open_cmd)
            .map_err(|e| format!("Registry write error: {e}"))?;

        let (supported_types, _) = hkcu
            .create_subkey(format!(r"{app_base}\SupportedTypes"))
            .map_err(|e| format!("Failed creating SupportedTypes: {e}"))?;
        let _ = supported_types.set_value(".glb", &"");
        let _ = supported_types.set_value(".gltf", &"");
        let _ = supported_types.set_value(".fbx", &"");

        let (cap_key, _) = hkcu
            .create_subkey(CAPABILITIES_PATH)
            .map_err(|e| format!("Failed creating Capabilities: {e}"))?;
        cap_key
            .set_value("ApplicationName", &APP_NAME)
            .map_err(|e| format!("Registry write error: {e}"))?;
        cap_key
            .set_value(
                "ApplicationDescription",
                &"Native Rust PBR 3D viewer for GLB, glTF, and FBX models",
            )
            .map_err(|e| format!("Registry write error: {e}"))?;

        let (fa_key, _) = hkcu
            .create_subkey(format!(r"{CAPABILITIES_PATH}\FileAssociations"))
            .map_err(|e| format!("Failed creating FileAssociations: {e}"))?;
        fa_key
            .set_value(".glb", &PROG_ID_GLB)
            .map_err(|e| format!("Registry write error: {e}"))?;
        fa_key
            .set_value(".gltf", &PROG_ID_GLTF)
            .map_err(|e| format!("Registry write error: {e}"))?;
        fa_key
            .set_value(".fbx", &PROG_ID_FBX)
            .map_err(|e| format!("Registry write error: {e}"))?;

        let (reg_apps, _) = hkcu
            .create_subkey(r"Software\RegisteredApplications")
            .map_err(|e| format!("Failed creating RegisteredApplications: {e}"))?;
        reg_apps
            .set_value("Facet", &CAPABILITIES_PATH)
            .map_err(|e| format!("Registry write error: {e}"))?;

        notify_explorer();
        Ok(get_status())
    }

    pub fn unregister() -> Result<FileAssocStatus, String> {
        let (_, exe_name) = current_exe_info()?;
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);

        let _ = hkcu.delete_subkey_all(format!(r"Software\Classes\{PROG_ID_GLB}"));
        let _ = hkcu.delete_subkey_all(format!(r"Software\Classes\{PROG_ID_GLTF}"));
        let _ = hkcu.delete_subkey_all(format!(r"Software\Classes\{PROG_ID_FBX}"));
        let _ = hkcu.delete_subkey_all(format!(r"Software\Classes\Applications\{exe_name}"));
        let _ = hkcu.delete_subkey_all(r"Software\Facet");

        if let Ok(reg_apps) =
            hkcu.open_subkey_with_flags(r"Software\RegisteredApplications", KEY_SET_VALUE)
        {
            let _ = reg_apps.delete_value("Facet");
        }

        for (ext, prog_id) in [
            (".glb", PROG_ID_GLB),
            (".gltf", PROG_ID_GLTF),
            (".fbx", PROG_ID_FBX),
        ] {
            if let Ok(owp) = hkcu.open_subkey_with_flags(
                format!(r"Software\Classes\{ext}\OpenWithProgids"),
                KEY_SET_VALUE,
            ) {
                let _ = owp.delete_value(prog_id);
            }
            if let Ok(ext_key) = hkcu.open_subkey_with_flags(
                format!(r"Software\Classes\{ext}"),
                KEY_READ | KEY_SET_VALUE,
            ) {
                if let Ok(val) = ext_key.get_value::<String, _>("") {
                    if val.eq_ignore_ascii_case(prog_id) {
                        let _ = ext_key.delete_value("");
                    }
                }
            }
        }

        notify_explorer();
        Ok(get_status())
    }
}

#[cfg(not(windows))]
mod imp {
    use super::FileAssocStatus;

    pub fn get_status() -> FileAssocStatus {
        FileAssocStatus {
            supported: false,
            registered: false,
            exe_path: String::new(),
            registered_command: None,
            user_choice_prog_id: None,
            matches_current_exe: false,
        }
    }

    pub fn register() -> Result<FileAssocStatus, String> {
        Err("Only supported on Windows".to_string())
    }

    pub fn unregister() -> Result<FileAssocStatus, String> {
        Err("Only supported on Windows".to_string())
    }
}

pub use imp::{get_status, register, unregister};
