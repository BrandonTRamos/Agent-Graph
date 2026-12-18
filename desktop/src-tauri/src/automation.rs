include!("app.rs");
fn main() {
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
