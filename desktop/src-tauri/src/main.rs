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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actions_link_rejects_untrusted_path_components_and_non_numeric_run_ids() {
        for (owner, repo, run) in [
            ("", "demo", "1"),
            (".hidden", "demo", "1"),
            ("owner/sub", "demo", "1"),
            ("owner", "../other", "1"),
            ("owner", "demo?redirect", "1"),
            ("owner", "demo", "1/jobs"),
            ("owner", "demo", "18446744073709551616"),
        ] {
            assert!(
                tauri::async_runtime::block_on(open_actions_run(
                    owner.into(),
                    repo.into(),
                    run.into()
                ))
                .is_err()
            );
        }
    }
}
