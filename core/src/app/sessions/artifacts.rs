//! Artifacts: files made while working in a checkout, such as screenshots,
//! page previews and images pasted into a prompt, kept in the main
//! checkout of the checkout's repository, under
//! `artifacts/<project>/<worktree>/` (see `artifacts/README.md`). The
//! server shows the artifacts of every repository it knows at
//! `/artifacts/`, each at `/artifacts/<project>/`, so they show wherever
//! the server runs, the installed app's too.

use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::services::git_worktree::{Checkout, find_checkout};

/// The folder in the main checkout that holds them.
const ARTIFACTS_FOLDER: &str = "artifacts";
/// Written in a repository's artifacts folder when it has none, so git
/// ignores everything saved there.
const GITIGNORE_FILE: &str = ".gitignore";
const GITIGNORE_CONTENTS: &str = "*\n";
/// The page that lists the files below a folder's address, built in so it
/// shows when the server runs in no checkout.
pub const INDEX_PAGE: &str = include_str!("../../../../artifacts/index.html");
/// The address of the list of every artifact the index reads.
const FILE_LIST_PATH: &str = "files.json";
/// The folder of the work done in a main checkout, not a linked worktree.
const MAIN_CHECKOUT_FOLDER: &str = "main";
/// The folder in a checkout's artifacts that images pasted into a prompt go in.
const PROMPT_IMAGES_FOLDER: &str = "prompt-images";
/// How many names a new prompt image tries before giving up.
const MAX_PROMPT_IMAGE_NAME_ATTEMPTS: u32 = 100;

/// Where one repository's artifacts are kept.
#[derive(Clone, Debug, PartialEq)]
pub struct ArtifactsServer {
    pub directory: PathBuf,
}

/// The artifacts the server shows, one repository's at each
/// `/artifacts/<project>/`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ArtifactsRepositories {
    repositories: Vec<ArtifactsServer>,
}

/// What an address below `/artifacts/` shows.
#[derive(Debug, PartialEq)]
pub enum FoundArtifact {
    /// Every artifact, for the index.
    FileList(Vec<ArtifactFile>),
    /// The index, `INDEX_PAGE`, for `/artifacts/` and a folder's address.
    Index,
    /// An artifact to send.
    File(PathBuf),
    Missing,
}

/// One artifact in the index's list.
#[derive(Debug, PartialEq, Serialize)]
pub struct ArtifactFile {
    /// Below the artifacts folder, `<project>/<worktree>/<file>`.
    pub path: String,
    pub size: u64,
    /// Milliseconds since 1970.
    pub modified: f64,
}

impl ArtifactsRepositories {
    /// The artifacts of the repositories whose main checkouts are
    /// `main_checkouts`. Of two with the same name, the first; one whose
    /// name can't be in an address is left out.
    pub fn new(main_checkouts: &[PathBuf]) -> Self {
        let mut repositories: Vec<ArtifactsServer> = Vec::new();
        for main_checkout in main_checkouts {
            let repository = ArtifactsServer::of_main_checkout(main_checkout);
            let project = repository.project();
            let known = repositories.iter().any(|known| known.project() == project);
            if !known && validate_folder_name(&project).is_ok() {
                repositories.push(repository);
            }
        }
        Self { repositories }
    }

    /// Whether `repository`'s artifacts are among those shown.
    pub fn contains(&self, repository: &ArtifactsServer) -> bool {
        self.repositories.contains(repository)
    }

    /// What `path`, below `/artifacts/` and decoded, shows: the list of
    /// files, the index, or a file, from the repository its first segment
    /// names. Never a hidden file or one outside a repository's project
    /// folder. Reads the disk, so call it off the async threads.
    pub fn find(&self, path: &str) -> FoundArtifact {
        if path == FILE_LIST_PATH {
            return FoundArtifact::FileList(self.list_files());
        }
        let segments: Vec<&str> = path
            .split('/')
            .filter(|segment| !segment.is_empty())
            .collect();
        if segments.iter().any(|segment| !is_plain_segment(segment)) {
            return FoundArtifact::Missing;
        }
        let Some(project) = segments.first() else {
            return FoundArtifact::Index;
        };
        match self
            .repositories
            .iter()
            .find(|repository| repository.project() == *project)
        {
            Some(repository) => repository.find(&segments),
            None => FoundArtifact::Missing,
        }
    }

    /// Every repository's files, newest first.
    fn list_files(&self) -> Vec<ArtifactFile> {
        let mut files: Vec<ArtifactFile> = self
            .repositories
            .iter()
            .flat_map(ArtifactsServer::list_files)
            .collect();
        files.sort_by(|a, b| b.modified.total_cmp(&a.modified));
        files
    }
}

impl ArtifactsServer {
    /// The artifacts of the repository whose main checkout is `main_checkout`.
    pub fn of_main_checkout(main_checkout: &Path) -> Self {
        Self {
            directory: main_checkout.join(ARTIFACTS_FOLDER),
        }
    }

    /// The name of the repository's main checkout, its folder's name.
    fn project(&self) -> String {
        self.directory
            .parent()
            .and_then(Path::file_name)
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    /// The address of a folder's index on the server.
    pub fn folder_path(&self, folder: &ArtifactsFolder) -> String {
        format!("/artifacts/{}/{}/", folder.project, folder.worktree)
    }

    /// The index for a folder or the file at `segments`, checked plain.
    fn find(&self, segments: &[&str]) -> FoundArtifact {
        let found = segments
            .iter()
            .fold(self.directory.clone(), |path, segment| path.join(segment));
        if found.is_dir() {
            FoundArtifact::Index
        } else if found.is_file() {
            FoundArtifact::File(found)
        } else {
            FoundArtifact::Missing
        }
    }

    /// The files in the repository's own project folder, without hidden ones.
    fn list_files(&self) -> Vec<ArtifactFile> {
        let project = self.project();
        let mut files = Vec::new();
        list_files_below(
            &self.directory.join(&project),
            &format!("{project}/"),
            &mut files,
        );
        files
    }

    /// Deletes a folder's artifacts, when it has any.
    pub async fn delete_folder(&self, folder: &ArtifactsFolder) -> Result<(), String> {
        let path = self.directory.join(&folder.project).join(&folder.worktree);
        match tokio::fs::remove_dir_all(&path).await {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(format!("Could not delete {}: {error}", path.display())),
        }
    }

    /// Saves an image pasted into a prompt in a folder's `prompt-images/`,
    /// under a new name, and returns its path.
    pub async fn save_prompt_image(
        &self,
        folder: &ArtifactsFolder,
        media_type: &str,
        bytes: &[u8],
    ) -> Result<PathBuf, String> {
        let extension = prompt_image_extension(media_type)?;
        let directory = self
            .directory
            .join(&folder.project)
            .join(&folder.worktree)
            .join(PROMPT_IMAGES_FOLDER);
        tokio::fs::create_dir_all(&directory)
            .await
            .map_err(|error| format!("Could not create {}: {error}", directory.display()))?;
        self.create_gitignore_if_missing().await?;
        let stem = format!("image-{}", chrono::Local::now().format("%Y%m%d-%H%M%S-%3f"));
        for attempt in 1..=MAX_PROMPT_IMAGE_NAME_ATTEMPTS {
            let file_name = match attempt {
                1 => format!("{stem}.{extension}"),
                _ => format!("{stem}-{attempt}.{extension}"),
            };
            let path = directory.join(file_name);
            match write_new_file(&path, bytes).await {
                Ok(()) => return Ok(path),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => {
                    return Err(format!("Could not save {}: {error}", path.display()));
                }
            }
        }
        Err(format!(
            "Could not find a free name for an image in {}",
            directory.display()
        ))
    }

    /// Makes git ignore the artifacts of a repository that doesn't
    /// already say what to ignore in them, such as one not made from the
    /// template.
    async fn create_gitignore_if_missing(&self) -> Result<(), String> {
        let path = self.directory.join(GITIGNORE_FILE);
        match write_new_file(&path, GITIGNORE_CONTENTS.as_bytes()).await {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
            Err(error) => Err(format!("Could not save {}: {error}", path.display())),
        }
    }
}

/// The artifacts of the repository `directory` is in, and the folder in
/// them of the checkout it is in.
pub async fn find_checkout_artifacts(
    directory: &Path,
) -> Result<(ArtifactsServer, ArtifactsFolder), String> {
    let checkout = find_checkout(directory).await?;
    let folder = ArtifactsFolder::of_checkout(&checkout)?;
    Ok((
        ArtifactsServer::of_main_checkout(&checkout.main_checkout),
        folder,
    ))
}

/// The file extension of an image type an agent can read.
fn prompt_image_extension(media_type: &str) -> Result<&'static str, String> {
    match media_type {
        "image/png" => Ok("png"),
        "image/jpeg" => Ok("jpg"),
        "image/gif" => Ok("gif"),
        "image/webp" => Ok("webp"),
        _ => Err(format!(
            "Can't attach a {media_type} image: only PNG, JPEG, GIF and WebP are supported"
        )),
    }
}

async fn write_new_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use tokio::io::AsyncWriteExt;
    let mut file = tokio::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .await?;
    file.write_all(bytes).await?;
    file.flush().await
}

/// Not empty, `.` or `..`, not hidden, and with no separator.
fn is_plain_segment(segment: &str) -> bool {
    !segment.starts_with('.') && !segment.contains('\\')
}

fn list_files_below(directory: &Path, prefix: &str, files: &mut Vec<ArtifactFile>) {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let path = format!("{prefix}{name}");
        let Ok(metadata) = std::fs::metadata(entry.path()) else {
            continue;
        };
        if metadata.is_dir() {
            list_files_below(&entry.path(), &format!("{path}/"), files);
        } else if metadata.is_file() {
            let modified = metadata
                .modified()
                .ok()
                .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0.0, |duration| duration.as_secs_f64() * 1000.0);
            files.push(ArtifactFile {
                path,
                size: metadata.len(),
                modified,
            });
        }
    }
}

/// The folder of one checkout's artifacts: its repository's main checkout's
/// name, then the worktree's name, or `main` for the main checkout.
#[derive(Clone, Debug, PartialEq)]
pub struct ArtifactsFolder {
    pub project: String,
    pub worktree: String,
}

impl ArtifactsFolder {
    /// The folder of the worktree named `worktree` of the repository whose
    /// main checkout is at `main_checkout`.
    pub fn new(main_checkout: &Path, worktree: &str) -> Result<Self, String> {
        let project = main_checkout
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        validate_folder_name(&project)?;
        validate_folder_name(worktree)?;
        Ok(Self {
            project,
            worktree: worktree.to_string(),
        })
    }

    /// The folder of the checkout `directory` is in.
    pub async fn of_directory(directory: &Path) -> Result<Self, String> {
        Self::of_checkout(&find_checkout(directory).await?)
    }

    /// The folder of `checkout`.
    pub fn of_checkout(checkout: &Checkout) -> Result<Self, String> {
        if checkout.path == checkout.main_checkout {
            return Self::new(&checkout.main_checkout, MAIN_CHECKOUT_FOLDER);
        }
        let worktree = checkout
            .path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        Self::new(&checkout.main_checkout, &worktree)
    }
}

/// A name safe as one segment of a path and of a URL.
fn validate_folder_name(name: &str) -> Result<(), String> {
    let allowed = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.');
    if name.is_empty() || name.starts_with('.') || !name.chars().all(allowed) {
        return Err(format!(
            "'{name}' can't name an artifacts folder: only letters, digits, -, _ and . are allowed"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server(directory: &Path) -> ArtifactsServer {
        ArtifactsServer {
            directory: directory.to_path_buf(),
        }
    }

    #[test]
    fn names_the_folder_after_the_project_and_the_worktree() {
        let folder = ArtifactsFolder::new(Path::new("/code/arc"), "arc-mobile-ux").unwrap();

        assert_eq!(folder.project, "arc");
        assert_eq!(folder.worktree, "arc-mobile-ux");
        assert_eq!(
            server(Path::new("/a")).folder_path(&folder),
            "/artifacts/arc/arc-mobile-ux/"
        );
    }

    #[test]
    fn refuses_names_that_arent_one_plain_path_segment() {
        let main_checkout = Path::new("/code/arc");

        assert!(ArtifactsFolder::new(main_checkout, "..").is_err());
        assert!(ArtifactsFolder::new(main_checkout, "a/b").is_err());
        assert!(ArtifactsFolder::new(main_checkout, ".hidden").is_err());
        assert!(ArtifactsFolder::new(main_checkout, "").is_err());
        assert!(ArtifactsFolder::new(Path::new("/my project"), "main").is_err());
    }

    #[tokio::test]
    async fn deletes_only_the_folders_artifacts() {
        let directory = tempfile::tempdir().unwrap();
        let kept = directory.path().join("arc/arc-other");
        let deleted = directory.path().join("arc/arc-done");
        std::fs::create_dir_all(&kept).unwrap();
        std::fs::create_dir_all(&deleted).unwrap();
        std::fs::write(deleted.join("shot.png"), "png").unwrap();
        let folder = ArtifactsFolder::new(Path::new("/code/arc"), "arc-done").unwrap();

        server(directory.path())
            .delete_folder(&folder)
            .await
            .unwrap();
        server(directory.path())
            .delete_folder(&folder)
            .await
            .unwrap();

        assert!(!deleted.exists());
        assert!(kept.exists());
    }

    #[tokio::test]
    async fn saves_prompt_images_under_new_names() {
        let directory = tempfile::tempdir().unwrap();
        let folder = ArtifactsFolder::new(Path::new("/code/arc"), "arc-x").unwrap();

        let first = server(directory.path())
            .save_prompt_image(&folder, "image/png", b"one")
            .await
            .unwrap();
        let second = server(directory.path())
            .save_prompt_image(&folder, "image/png", b"two")
            .await
            .unwrap();

        assert_ne!(first, second);
        assert!(first.starts_with(directory.path().join("arc/arc-x/prompt-images")));
        assert_eq!(first.extension().unwrap(), "png");
        assert_eq!(std::fs::read(&first).unwrap(), b"one");
        assert_eq!(std::fs::read(&second).unwrap(), b"two");
    }

    #[tokio::test]
    async fn prompt_images_are_ignored_by_git_keeping_an_existing_gitignore() {
        let directory = tempfile::tempdir().unwrap();
        let folder = ArtifactsFolder::new(Path::new("/code/other"), "main").unwrap();
        let gitignore = directory.path().join(".gitignore");

        server(directory.path())
            .save_prompt_image(&folder, "image/png", b"one")
            .await
            .unwrap();
        assert_eq!(std::fs::read_to_string(&gitignore).unwrap(), "*\n");

        std::fs::write(&gitignore, "*\n!README.md\n").unwrap();
        server(directory.path())
            .save_prompt_image(&folder, "image/png", b"two")
            .await
            .unwrap();
        assert_eq!(
            std::fs::read_to_string(&gitignore).unwrap(),
            "*\n!README.md\n"
        );
    }

    #[tokio::test]
    async fn refuses_prompt_images_of_other_types() {
        let directory = tempfile::tempdir().unwrap();
        let folder = ArtifactsFolder::new(Path::new("/code/arc"), "arc-x").unwrap();

        let saved = server(directory.path())
            .save_prompt_image(&folder, "image/svg+xml", b"<svg/>")
            .await;

        assert!(saved.is_err());
        assert!(!directory.path().join("arc").exists());
    }

    #[tokio::test]
    async fn the_main_checkout_has_the_main_folder() {
        let directory = tempfile::tempdir().unwrap();
        let repository = directory.path().join("project");
        std::fs::create_dir_all(&repository).unwrap();
        let initialized = std::process::Command::new("git")
            .args(["init", "-q"])
            .current_dir(&repository)
            .status()
            .unwrap();
        assert!(initialized.success());

        let folder = ArtifactsFolder::of_directory(&repository).await.unwrap();

        assert_eq!(folder.project, "project");
        assert_eq!(folder.worktree, "main");
    }

    /// A main checkout named `project` in `directory`, with its artifacts
    /// folder.
    fn main_checkout(directory: &Path, project: &str) -> PathBuf {
        let main_checkout = directory.join(project);
        std::fs::create_dir_all(main_checkout.join(ARTIFACTS_FOLDER)).unwrap();
        main_checkout
    }

    #[test]
    fn finds_files_the_index_for_folders_and_nothing_hidden_or_outside() {
        let directory = tempfile::tempdir().unwrap();
        let arc = main_checkout(directory.path(), "arc");
        let artifacts = arc.join(ARTIFACTS_FOLDER);
        let worktree = artifacts.join("arc/arc-x");
        std::fs::create_dir_all(&worktree).unwrap();
        std::fs::write(worktree.join("shot.png"), "png").unwrap();
        std::fs::write(worktree.join(".secret"), "hidden").unwrap();
        std::fs::write(artifacts.join("outside.txt"), "outside").unwrap();
        let repositories = ArtifactsRepositories::new(&[arc]);

        assert_eq!(
            repositories.find("arc/arc-x/shot.png"),
            FoundArtifact::File(worktree.join("shot.png"))
        );
        assert_eq!(repositories.find("arc/arc-x/"), FoundArtifact::Index);
        assert_eq!(repositories.find(""), FoundArtifact::Index);
        assert_eq!(
            repositories.find("arc/arc-x/.secret"),
            FoundArtifact::Missing
        );
        assert_eq!(repositories.find("../outside.txt"), FoundArtifact::Missing);
        assert_eq!(
            repositories.find("arc/../outside.txt"),
            FoundArtifact::Missing
        );
        assert_eq!(repositories.find("arc/missing.png"), FoundArtifact::Missing);
        assert_eq!(repositories.find("other/main/"), FoundArtifact::Missing);
    }

    #[test]
    fn finds_each_projects_files_in_its_own_repository() {
        let directory = tempfile::tempdir().unwrap();
        let arc = main_checkout(directory.path(), "arc");
        let other = main_checkout(directory.path(), "other");
        let other_shot = other.join("artifacts/other/main/shot.png");
        std::fs::create_dir_all(other_shot.parent().unwrap()).unwrap();
        std::fs::write(&other_shot, "png").unwrap();
        let stale = arc.join("artifacts/other/main/stale.png");
        std::fs::create_dir_all(stale.parent().unwrap()).unwrap();
        std::fs::write(&stale, "png").unwrap();
        let repositories = ArtifactsRepositories::new(&[arc.clone(), other, arc.clone()]);

        assert_eq!(
            repositories.find("other/main/shot.png"),
            FoundArtifact::File(other_shot)
        );
        assert_eq!(
            repositories.find("other/main/stale.png"),
            FoundArtifact::Missing
        );
        let FoundArtifact::FileList(files) = repositories.find("files.json") else {
            panic!("expected the list");
        };
        let paths: Vec<&str> = files.iter().map(|file| file.path.as_str()).collect();
        assert_eq!(paths, ["other/main/shot.png"]);
        assert!(repositories.contains(&ArtifactsServer::of_main_checkout(&arc)));
    }

    #[test]
    fn lists_the_projects_files_newest_first() {
        let directory = tempfile::tempdir().unwrap();
        let arc = main_checkout(directory.path(), "arc");
        let worktree = arc.join("artifacts/arc/arc-x");
        std::fs::create_dir_all(&worktree).unwrap();
        std::fs::write(arc.join("artifacts/README.md"), "readme").unwrap();
        std::fs::write(worktree.join("older.png"), "old").unwrap();
        std::fs::write(worktree.join(".hidden"), "hidden").unwrap();
        let older = std::fs::OpenOptions::new()
            .write(true)
            .open(worktree.join("older.png"))
            .unwrap();
        older
            .set_modified(std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1))
            .unwrap();
        std::fs::write(worktree.join("newer.png"), "newer").unwrap();

        let FoundArtifact::FileList(files) = ArtifactsRepositories::new(&[arc]).find("files.json")
        else {
            panic!("expected the list");
        };

        let paths: Vec<&str> = files.iter().map(|file| file.path.as_str()).collect();
        assert_eq!(paths, ["arc/arc-x/newer.png", "arc/arc-x/older.png"]);
        assert_eq!(files[0].size, 5);
    }
}
