use super::*;
use std::{collections::BTreeSet, io::Write, path::Path};

// Caller holds the permissions write lock across impact, revision and rename.
pub(super) fn edit(
    source: &Source,
    name: &str,
    text: Option<String>,
    expected: Option<String>,
    scoped: bool,
    projects: Vec<String>,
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
    let mut workflows = BTreeSet::new();
    let mut calls = vec![];
    // A project may call a Global Workflow, never the reverse. Only the
    // selected directory can directly reference this asset.
    let mut roots = vec![(dir.clone(), String::new())];
    for project in projects {
        let root = PathBuf::from(project).join(".agent-graph/workflows");
        if root
            .canonicalize()
            .as_ref()
            .is_ok_and(|actual| actual == &root)
        {
            roots.push((root.clone(), format!("{}/", root.display())));
        }
    }
    for (root, prefix) in roots {
        if !root.exists() {
            continue;
        }
        for entry in fs::read_dir(&root)? {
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
            let filename = format!("{prefix}{filename}");
            for step in def["steps"].as_array().into_iter().flatten() {
                if root == dir
                    && step["promptFile"]
                        .as_str()
                        .is_some_and(|f| Path::new(f) == Path::new(name))
                {
                    workflows.insert(filename.clone());
                }
                let call = &step["subworkflow"];
                if let Some(child) = call["file"].as_str() {
                    match call["scope"].as_str() {
                        Some("global") if source.project.is_none() => {
                            calls.push((filename.clone(), child.to_owned()))
                        }
                        Some("project") if source.project.is_some() || !prefix.is_empty() => {
                            calls.push((filename.clone(), format!("{prefix}{child}")))
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    loop {
        let n = workflows.len();
        for (parent, child) in &calls {
            if workflows.contains(child) {
                workflows.insert(parent.clone());
            }
        }
        if workflows.len() == n {
            break;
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
