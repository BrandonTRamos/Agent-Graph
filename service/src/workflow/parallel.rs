//! Check the same Dependency graph at the earliest point its members are known:
//! fixed paths at authoring, input items at capture, Step outputs at expansion.
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

#[derive(Serialize, Deserialize, Eq, PartialEq, Hash)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Dependency {
    pub branch_id: String,
    pub milestone: String,
}

pub fn path<'a>(config: &'a Value, branch: &'a Value) -> &'a Value {
    if config.get("collection").is_some() {
        config
    } else {
        branch
    }
}

pub fn dependencies(config: &Value, items: &[Value]) -> Result<Vec<Vec<Dependency>>> {
    let mut ids = HashMap::new();
    for (index, item) in items.iter().enumerate() {
        let id = item["id"]
            .as_str()
            .with_context(|| format!("item {index}: expected a string branch id"))?;
        ensure!(!id.trim().is_empty(), "item {index}: empty branch id");
        ensure!(ids.insert(id, index).is_none(), "duplicate branch id {id}");
    }
    let mut downstream = vec![Vec::new(); items.len()];
    let mut counts = Vec::new();
    let mut plan = Vec::new();
    let mut ready = Vec::new();
    for (index, item) in items.iter().enumerate() {
        let id = &item["id"];
        let deps: Vec<Dependency> = item
            .get("dependsOn")
            .cloned()
            .map(serde_json::from_value)
            .transpose()
            .with_context(|| {
                format!("branch {id}.dependsOn: expected an array of branchId and milestone pairs")
            })?
            .unwrap_or_default();
        let mut seen = HashSet::new();
        for dep in &deps {
            let name = &dep.branch_id;
            let producer = *ids
                .get(name.as_str())
                .with_context(|| format!("branch {id}: unknown prerequisite branch {name}"))?;
            let steps = path(config, &items[producer])["steps"].as_array().unwrap();
            ensure!(
                steps.iter().any(|s| s["milestone"] == dep.milestone),
                "branch {id}: {name} has no milestone {}",
                dep.milestone
            );
            ensure!(
                seen.insert(dep),
                "branch {id}: duplicate dependency on {name}.{}",
                dep.milestone
            );
            downstream[producer].push(index);
        }
        counts.push(deps.len());
        if deps.is_empty() {
            ready.push(index)
        }
        plan.push(deps);
    }
    while let Some(index) = ready.pop() {
        for &dest in &downstream[index] {
            counts[dest] -= 1;
            if counts[dest] == 0 {
                ready.push(dest)
            }
        }
    }
    let blocked: Vec<_> = items
        .iter()
        .zip(counts)
        .filter(|(_, n)| *n > 0)
        .map(|(item, _)| item["id"].as_str().unwrap())
        .collect();
    ensure!(
        blocked.is_empty(),
        "dependency cycle blocks branches {}",
        blocked.join(", ")
    );
    Ok(plan)
}

pub(super) fn check_inputs(definition: &Value, inputs: &Value) -> Result<()> {
    for step in super::all_steps(&definition["steps"]) {
        let config = &step["parallel"];
        if let Some(text) = config["collection"].as_str() {
            let reference = super::Reference::parse(text)?;
            if let Some(key) = reference.path.strip_prefix("inputs.")
                && let Some(value) = inputs.get(key).or(reference.fallback.as_ref())
            {
                dependencies(
                    config,
                    value.as_array().context("Expected collection array")?,
                )
                .with_context(|| format!("Step {}.parallel.collection", step["id"]))?;
            }
        }
    }
    Ok(())
}

pub fn agents(step: &Value) -> impl Iterator<Item = &Value> {
    let config = &step["parallel"];
    std::iter::once(config)
        .chain(config["branches"].as_array().into_iter().flatten())
        .flat_map(|path| path["steps"].as_array().into_iter().flatten())
        .filter(|s| s.get("agent").is_some())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn multiple_milestones_on_one_producer_are_distinct_but_repeated_pairs_are_invalid() {
        let config = json!({"collection":"{{inputs.items}}","steps":[{"milestone":"built"},{"milestone":"tested"}]});
        let mut items = [
            json!({"id":"ship","dependsOn":[{"branchId":"build","milestone":"built"},{"branchId":"build","milestone":"tested"}]}),
            json!({"id":"build"}),
        ];
        let plan = dependencies(&config, &items).unwrap();
        assert_eq!(plan[0].len(), 2);
        assert!(plan[1].is_empty());
        items[0]["dependsOn"][1]["milestone"] = json!("built");
        assert!(
            dependencies(&config, &items)
                .err()
                .unwrap()
                .to_string()
                .contains("duplicate dependency")
        );
        items[1]["id"] = json!(42);
        assert!(
            dependencies(&config, &items)
                .err()
                .unwrap()
                .to_string()
                .contains("item 1")
        );
    }
}
