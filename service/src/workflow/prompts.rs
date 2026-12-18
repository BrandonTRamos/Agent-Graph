use super::*;
use std::{collections::BTreeSet, io::Write, path::Path};

// Caller holds the permissions write lock across impact, revision and rename.
pub(super) fn edit(
    source: &Source,
    name: &str,
    text: Option<String>,
    expected: Option<String>,
    scoped: bool,
) -> Result<Value> {
    let creating = text.is_some() && expected.is_none();
    ensure!(
        name.ends_with(".md")
            && name
                .split('/')
                .all(|c| !c.is_empty() && c != "." && c != ".."),
        "Choose a relative Markdown path inside the Workflow directory"
    );
    let dir = path(source, creating)?.parent().unwrap().to_path_buf();
    let mut file = dir.clone();
    for part in name.split('/') {
        file.push(part);
        ensure!(!file.is_symlink(), "Prompt paths cannot include symlinks");
    }
    // Only Workflows in the same directory can reference this asset.
    let mut workflows = BTreeSet::new();
    if dir.exists() {
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            let Some(filename) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if !filename.ends_with(".workflow.json") || !entry.file_type()?.is_file() {
                continue;
            }
            let Ok(def) = serde_json::from_slice::<Value>(&fs::read(entry.path())?) else {
                continue;
            };
            if super::all_steps(&def["steps"]).iter().any(|step| {
                step["promptFile"]
                    .as_str()
                    .is_some_and(|f| Path::new(f) == Path::new(name))
            }) {
                workflows.insert(filename);
            }
        }
    }
    if scoped {
        ensure!(
            workflows.iter().all(|f| f == &source.file)
                && (creating || workflows.contains(&source.file)),
            "Shared or unrelated Prompt. Ask the owner to inspect it in the desktop."
        );
    }
    let previous = if file.exists() {
        ensure!(file.is_file(), "Expected a Markdown file");
        Some(fs::read_to_string(&file)?)
    } else {
        None
    };
    let digest = |content: &str| revision(json!([content, workflows]).to_string().as_bytes());
    let content = if let Some(text) = text {
        crate::execution::reject_credentials(&json!(text))?;
        ensure!(
            expected == previous.as_deref().map(digest),
            "Prompt or affected Workflows changed. Reload before saving."
        );
        let parent = file.parent().unwrap();
        fs::create_dir_all(parent)?;
        let mut temp = tempfile::NamedTempFile::new_in(parent)?;
        temp.write_all(text.as_bytes())?;
        temp.as_file().sync_all()?;
        if creating {
            temp.persist_noclobber(file)?;
        } else {
            temp.persist(file)?;
        }
        text
    } else {
        previous.context("Prompt not found. Create it before saving the Workflow.")?
    };
    crate::execution::reject_credentials(&json!(content))?;
    Ok(json!({"revision":digest(&content),"text":content,"workflows":workflows}))
}
