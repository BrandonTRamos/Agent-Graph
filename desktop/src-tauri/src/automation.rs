include!("app.rs");
fn main() {
    #[cfg(target_os = "linux")]
    if std::env::args().nth(1).as_deref() == Some("--benchmark-build") {
        if !cfg!(debug_assertions) && x11_without_dri3() {
            println!("{} x11-no-dri3", env!("AG_BUILD"));
        }
        return;
    }
    launch();
}

// Observe startup failures too, before the application bundle executes.
// No exception details or application data leave this WebView.
fn desktop_builder() -> tauri::Builder<tauri::Wry> {
    tauri::Builder::default().plugin(
        tauri::plugin::Builder::<tauri::Wry>::new("journeys")
            .js_init_script(
                r#"window.__journeyErrors = 0;
                for (const name of ['error', 'unhandledrejection'])
                    window.addEventListener(name, () => window.__journeyErrors++);"#,
            )
            .build(),
    )
}
