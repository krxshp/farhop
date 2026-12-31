use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PingResponse {
    pub app_version: String,
    pub core_version: String,
}

#[tauri::command]
fn ping() -> PingResponse {
    PingResponse {
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        core_version: farhop_core::core_version().to_string(),
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![ping])
        .run(tauri::generate_context!())
        .expect("error while running Farhop");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ping_reports_versions() {
        let response = ping();
        assert_eq!(response.app_version, env!("CARGO_PKG_VERSION"));
        assert_eq!(response.core_version, farhop_core::core_version());
    }
}
