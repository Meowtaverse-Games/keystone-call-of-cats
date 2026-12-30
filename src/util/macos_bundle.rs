use std::path::{Path, PathBuf};

pub(crate) fn asset_dir(executable: &Path) -> Option<PathBuf> {
    let macos = executable.parent()?;
    let contents = macos.parent()?;
    if !executable.is_absolute()
        || macos.file_name()? != "MacOS"
        || contents.file_name()? != "Contents"
    {
        return None;
    }

    let assets = contents.join("Resources").join("assets");
    assets.is_dir().then_some(assets)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{env, fs, process};

    #[test]
    fn only_use_assets_in_a_complete_bundle() {
        let root = env::temp_dir().join(format!("keystone-bundle-{}", process::id()));
        fs::create_dir(&root).unwrap();
        let contents = root.join("KeystoneCC.app").join("Contents");
        let executable = contents.join("MacOS").join("keystone-cc");
        fs::create_dir_all(executable.parent().unwrap()).unwrap();
        assert_eq!(asset_dir(&executable), None);

        let assets = contents.join("Resources").join("assets");
        fs::create_dir_all(&assets).unwrap();
        assert_eq!(asset_dir(&executable), Some(assets));
        assert_eq!(asset_dir(&contents.join("keystone-cc")), None);

        let release = root.join("target").join("release");
        fs::create_dir_all(release.join("Resources").join("assets")).unwrap();
        assert_eq!(asset_dir(&release.join("keystone-cc")), None);
        assert_eq!(asset_dir(&release.join("MacOS").join("keystone-cc")), None);
        fs::remove_dir_all(root).unwrap();
    }
}
