include!("app.rs");

fn main() {
    // Never let a WebDriver session inherit the installed desktop's authority.
    for name in [
        "TAURI_WEBVIEW_AUTOMATION",
        "WEBKIT_INSPECTOR_SERVER",
        "WEBKIT_INSPECTOR_HTTP_SERVER",
    ] {
        if std::env::var_os(name).is_some() {
            eprintln!("Remote desktop control disabled");
            std::process::exit(78);
        }
    }
    launch();
}

fn desktop_builder() -> tauri::Builder<tauri::Wry> {
    tauri::Builder::default()
}
