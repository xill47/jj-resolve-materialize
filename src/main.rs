use anyhow::{anyhow, Result};
use jj_lib::backend::TreeValue;
use jj_lib::config::StackedConfig;
use jj_lib::conflicts::try_materialize_file_conflict_value;
use jj_lib::repo::StoreFactories;
use jj_lib::settings::UserSettings;
use jj_lib::workspace::{default_working_copy_factories, DefaultWorkspaceLoaderFactory, WorkspaceLoaderFactory};
use pollster::FutureExt;
use std::env::current_dir;
use std::fs::write;
use std::path::PathBuf;

const WORKSPACE_PATH: Option<&str> = None;

fn main() -> Result<()> {
    let factory = DefaultWorkspaceLoaderFactory;
    let repo_base_path = find_workspace_root(WORKSPACE_PATH.map(PathBuf::from))?.as_path().to_owned();
    let loader = factory.create(repo_base_path.as_path())?;
    let user_config = UserSettings::from_config(StackedConfig::with_defaults())?;
    let workspace = loader.load(&user_config, &StoreFactories::default(), &default_working_copy_factories())?;
    let repo_loader = workspace.repo_loader();
    let head = repo_loader.load_at_head()?;
    let head_operation = head.operation();
    let commit_id = head_operation.view()?
        .get_wc_commit_id(workspace.workspace_name())
        .ok_or_else(|| anyhow!("No wc commit id"))?
        .to_owned();

    let store = repo_loader.store();
    let commit = store.get_commit(&commit_id)?;
    let tree = commit.tree()?;
    for (path, conflict) in tree.conflicts() {
        println!("Materializing {path:?} versions");
        let conflict = conflict?;
        for file in conflict.iter().flatten() {
            if matches!(file, TreeValue::File { .. }) {
                let materialized_conflict = try_materialize_file_conflict_value(store,
                                                                 path.as_ref(),
                                                                 &conflict).block_on()?
                    .ok_or_else(|| anyhow!("No materialized conflict"))?;
                for (i, adds) in materialized_conflict.contents.adds().enumerate() {
                    let mut file_path = path.to_fs_path(&repo_base_path)?;
                    let file_stem = file_path.file_stem()
                        .and_then(|s| s.to_str())
                        .ok_or_else(|| anyhow!("No file stem"))?;
                    let file_ext = file_path.extension()
                        .and_then(|s| s.to_str())
                        .ok_or_else(|| anyhow!("No file extension"))?;
                    let file_name = format!("{file_stem}.{i}.{file_ext}");
                    file_path.set_file_name(&file_name);
                    write(file_path, adds)?;
                }
            } else { 
                println!("File was not a file: {file:?}");
            }
        }
    }
    Ok(())
}

fn find_workspace_root(dir: Option<PathBuf>) -> Result<PathBuf> {
    let dir = match dir {
        Some(d) => d,
        None => current_dir()?
    };
    dir.ancestors()
        .find(|p| p.join(".jj").is_dir())
        .map(PathBuf::from)
        .ok_or_else(|| anyhow!("No jj workspace root found"))
}