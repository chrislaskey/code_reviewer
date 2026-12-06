//! The directories the person lists for new sessions' repositories, kept
//! in `session_directories.json` in the server's data folder. Each is a
//! repository or a folder of them, looked into one level deep. They are
//! the watched directories too, where the app's worktrees are found, so a
//! session is only ever made in a repository the list holds: one typed as
//! a custom path is added to it. With none listed, nothing is watched.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use serde::{Deserialize, Serialize};

use crate::app::sessions::expand_home;
use crate::app::sessions::host::data_directory;
use crate::app::sessions::private_file::{read_json_or_default, write_private_json};
use crate::deployment::Deployment;
use crate::services::git_worktree;

/// The most directories the list keeps.
const MAX_DIRECTORIES: usize = 100;

/// The listed directories, and the file they are kept in.
pub struct SessionDirectories {
    path: PathBuf,
    directories: Mutex<Vec<String>>,
}

impl SessionDirectories {
    /// The directories in their file in `data_directory`, or none when
    /// there is no file.
    pub fn open(data_directory: &Path) -> Result<Self, String> {
        let path = data_directory.join("session_directories.json");
        Ok(Self {
            directories: Mutex::new(read_json_or_default(&path)?),
            path,
        })
    }

    /// No directories yet, kept from now on in their file in `data_directory`.
    pub fn empty(data_directory: &Path) -> Self {
        Self {
            path: data_directory.join("session_directories.json"),
            directories: Mutex::new(Vec::new()),
        }
    }

    /// The directories as listed, `~` kept.
    pub fn list(&self) -> Vec<String> {
        lock(&self.directories).clone()
    }

    /// Adds the repository whose main checkout is `main_checkout` to the
    /// list, unless a listed directory holds it already. Answers whether
    /// it was added.
    pub async fn add_repository(&self, main_checkout: &Path) -> Result<bool, String> {
        let listed = self.list();
        let expanded: Vec<PathBuf> = listed.iter().map(|path| expand_home(path)).collect();
        let found = git_worktree::list_main_checkouts(&expanded).await;
        if found.iter().any(|repository| repository == main_checkout) {
            return Ok(false);
        }
        let home = std::env::var("HOME").ok();
        let added = shorten_home(main_checkout, home.as_deref());
        self.update(listed.into_iter().chain([added]).collect())?;
        Ok(true)
    }

    /// Replaces the list with `directories`, checked by `validate`, and
    /// writes its file. Answers the list as kept.
    pub fn update(&self, directories: Vec<String>) -> Result<Vec<String>, String> {
        let directories = validate(directories)?;
        let mut kept = lock(&self.directories);
        write_private_json(&self.path, &directories)?;
        *kept = directories.clone();
        Ok(directories)
    }
}

/// Whether the server `deployment` runs lists any directory, read from
/// its file in the server's data folder.
pub fn is_any_listed(deployment: &Deployment) -> Result<bool, String> {
    let directories = SessionDirectories::open(&data_directory(deployment))?;
    Ok(!directories.list().is_empty())
}

/// The directories trimmed, the blank ones and repeats dropped. Each must
/// start with `/` or `~`.
pub fn validate(directories: Vec<String>) -> Result<Vec<String>, String> {
    let mut kept: Vec<String> = Vec::new();
    for directory in directories {
        let directory = directory.trim();
        if directory.is_empty() || kept.iter().any(|listed| listed == directory) {
            continue;
        }
        if directory != "~" && !directory.starts_with("~/") && !directory.starts_with('/') {
            return Err(format!(
                "{directory} is not a full path: start it with / or ~/"
            ));
        }
        kept.push(directory.to_string());
    }
    if kept.len() > MAX_DIRECTORIES {
        return Err(format!("List at most {MAX_DIRECTORIES} directories"));
    }
    Ok(kept)
}

/// The listed directories, each with how many repositories it holds, and
/// those repositories, for the new session page to offer.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct DirectoriesWithRepositories {
    pub directories: Vec<ListedDirectory>,
    /// Every repository found, once each, sorted by label.
    pub repositories: Vec<Repository>,
}

/// One listed directory.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct ListedDirectory {
    /// As listed, `~` kept.
    pub path: String,
    /// Whether the directory is there.
    pub exists: bool,
    /// The repositories in it or that it is.
    pub repository_count: usize,
}

/// A repository a new session can be a worktree of.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Repository {
    /// Its full path.
    pub path: String,
    /// Its folder's name, with its parent folder when another has the same name.
    pub label: String,
}

/// The repositories in `directories`, each found again on disk.
pub async fn list_with_repositories(directories: &[String]) -> DirectoriesWithRepositories {
    let mut listed = Vec::new();
    let mut found: Vec<PathBuf> = Vec::new();
    for directory in directories {
        let expanded = expand_home(directory);
        let repositories = git_worktree::list_main_checkouts(std::slice::from_ref(&expanded)).await;
        listed.push(ListedDirectory {
            path: directory.clone(),
            exists: tokio::fs::metadata(&expanded)
                .await
                .is_ok_and(|metadata| metadata.is_dir()),
            repository_count: repositories.len(),
        });
        for repository in repositories {
            if !found.contains(&repository) {
                found.push(repository);
            }
        }
    }
    DirectoriesWithRepositories {
        directories: listed,
        repositories: label_repositories(&found, std::env::var("HOME").ok().as_deref()),
    }
}

/// Each repository labeled by its folder's name, with its parent folder
/// (`~` for the home directory) when the name is not unique; sorted by label.
fn label_repositories(paths: &[PathBuf], home: Option<&str>) -> Vec<Repository> {
    let name_of = |path: &Path| {
        path.file_name().map_or_else(
            || path.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        )
    };
    let mut name_counts: BTreeMap<String, usize> = BTreeMap::new();
    for path in paths {
        *name_counts.entry(name_of(path)).or_default() += 1;
    }
    let mut repositories: Vec<Repository> = paths
        .iter()
        .map(|path| {
            let name = name_of(path);
            let label = if name_counts[&name] > 1 {
                let parent = path.parent().unwrap_or(path);
                format!("{name} ({})", shorten_home(parent, home))
            } else {
                name
            };
            Repository {
                path: path.display().to_string(),
                label,
            }
        })
        .collect();
    repositories.sort_by_key(|repository| repository.label.to_lowercase());
    repositories
}

/// `path` with the home directory written as `~`.
fn shorten_home(path: &Path, home: Option<&str>) -> String {
    match home.and_then(|home| path.strip_prefix(home).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => "~".to_string(),
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_directories_validate_trims_and_drops_blanks_and_repeats() {
        let directories = vec![
            " ~/code ".to_string(),
            String::new(),
            "~/code".to_string(),
            "/opt/repo".to_string(),
            "~".to_string(),
        ];
        assert_eq!(
            validate(directories).expect("valid"),
            ["~/code", "/opt/repo", "~"]
        );
    }

    #[test]
    fn session_directories_validate_refuses_a_relative_path() {
        let error = validate(vec!["code".to_string()]).expect_err("relative");
        assert!(error.contains("code is not a full path"), "{error}");
        assert!(validate(vec!["~code".to_string()]).is_err());
    }

    #[tokio::test]
    async fn session_directories_add_a_repository_unless_a_listed_directory_holds_it() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path().canonicalize().expect("canonical");
        let code = root.join("code");
        let listed_repository = code.join("one");
        let other_repository = root.join("elsewhere").join("two");
        for repository in [&listed_repository, &other_repository] {
            std::fs::create_dir_all(repository.join(".git")).expect("made");
        }
        let directories = SessionDirectories::empty(&root);
        directories
            .update(vec![code.display().to_string()])
            .expect("updated");

        let added = directories
            .add_repository(&listed_repository)
            .await
            .expect("checked");
        assert!(!added, "~/code holds it");
        let added = directories
            .add_repository(&other_repository)
            .await
            .expect("checked");
        assert!(added);
        assert_eq!(
            directories.list(),
            [
                code.display().to_string(),
                other_repository.display().to_string()
            ]
        );
    }

    #[test]
    fn session_directories_are_kept_in_their_file() {
        let folder = tempfile::tempdir().expect("a folder");
        SessionDirectories::empty(folder.path())
            .update(vec!["~/code".to_string(), "/opt/repo".to_string()])
            .expect("updated");

        let reopened = SessionDirectories::open(folder.path()).expect("opened");
        assert_eq!(reopened.list(), ["~/code", "/opt/repo"]);
    }

    #[test]
    fn session_directories_label_repositories_by_name_and_parent_when_repeated() {
        let paths = [
            PathBuf::from("/home/me/code/web"),
            PathBuf::from("/home/me/code/api"),
            PathBuf::from("/home/me/work/api"),
            PathBuf::from("/srv/Arc"),
        ];
        let labels: Vec<(String, String)> = label_repositories(&paths, Some("/home/me"))
            .into_iter()
            .map(|repository| (repository.label, repository.path))
            .collect();
        assert_eq!(
            labels,
            [
                ("api (~/code)".to_string(), "/home/me/code/api".to_string()),
                ("api (~/work)".to_string(), "/home/me/work/api".to_string()),
                ("Arc".to_string(), "/srv/Arc".to_string()),
                ("web".to_string(), "/home/me/code/web".to_string()),
            ]
        );
    }

    #[tokio::test]
    async fn session_directories_list_repositories_in_a_folder_and_one_listed_alone() {
        let folder = tempfile::tempdir().expect("a folder");
        let code = folder.path().join("code");
        for repository in ["one", "two"] {
            std::fs::create_dir_all(code.join(repository).join(".git")).expect("made");
        }
        std::fs::create_dir_all(code.join("notes")).expect("made");
        let alone = folder.path().join("elsewhere").join("three");
        std::fs::create_dir_all(alone.join(".git")).expect("made");
        let missing = folder.path().join("missing");
        let listed: Vec<String> = [&code, &alone, &code.join("one"), &missing]
            .iter()
            .map(|path| path.display().to_string())
            .collect();

        let found = list_with_repositories(&listed).await;

        let counts: Vec<(bool, usize)> = found
            .directories
            .iter()
            .map(|directory| (directory.exists, directory.repository_count))
            .collect();
        assert_eq!(counts, [(true, 2), (true, 1), (true, 1), (false, 0)]);
        let labels: Vec<&str> = found
            .repositories
            .iter()
            .map(|repository| repository.label.as_str())
            .collect();
        assert_eq!(labels, ["one", "three", "two"]);
    }
}
