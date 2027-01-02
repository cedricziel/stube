//! Deleting every stored file of a household that is purged (household-deletion
//! design D2).

use std::path::Path;

use futures_util::{StreamExt as _, TryStreamExt as _};
use object_store::ObjectStore as _;
use object_store::path::Path as ObjectPath;
use stube_sdk::{BlobError, HouseholdId};

use crate::layout::VERSION;
use crate::space::store_failed;
use crate::store::BlobStore;

impl BlobStore {
    /// Deletes every object and staging file of `household`, and its folders. Returns
    /// how many files there were. Calling it again is harmless.
    ///
    /// # Errors
    ///
    /// [`BlobError::Unavailable`] when the storage is away, so a missing disk is not
    /// taken for an empty one, or when it cannot be read or written.
    pub async fn purge_household(&self, household: HouseholdId) -> Result<u64, BlobError> {
        self.check_storage().await?;
        let id = household.uuid().to_string();
        let backend = self.backend();
        let objects = match backend.local_root() {
            // The store's own listing follows links and skips unfinished files.
            Some(root) => remove_folder(&root.join(VERSION).join(&id)).await?,
            None => self.remove_objects(&id).await?,
        };
        Ok(objects + remove_folder(&backend.staging_dir().join(&id)).await?)
    }

    async fn remove_objects(&self, household: &str) -> Result<u64, BlobError> {
        let store = self.backend().store();
        let prefix = ObjectPath::from(format!("{VERSION}/{household}"));
        let found = store.list(Some(&prefix)).map_ok(|object| object.location);
        store
            .delete_stream(found.boxed())
            .try_fold(0, |count, _| std::future::ready(Ok(count + 1)))
            .await
            .map_err(|error| store_failed(&error))
    }
}

/// Removes `folder` and returns how many files it held, without following a link.
async fn remove_folder(folder: &Path) -> Result<u64, BlobError> {
    let folder = folder.to_owned();
    let removed = tokio::task::spawn_blocking(move || match count_files(&folder) {
        Ok(files) => std::fs::remove_dir_all(&folder).map(|()| files),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(0),
        Err(error) => Err(error),
    });
    removed
        .await
        .map_err(|error| BlobError::Backend(error.to_string()))?
        .map_err(|error| BlobError::Unavailable(format!("removing files: {}", error.kind())))
}

fn count_files(folder: &Path) -> std::io::Result<u64> {
    let mut files = 0;
    for entry in std::fs::read_dir(folder)? {
        let entry = entry?;
        files += if entry.file_type()?.is_dir() {
            count_files(&entry.path())?
        } else {
            1
        };
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use object_store::ObjectStoreExt as _;
    use stube_sdk::BlobHash;
    use uuid::Uuid;

    use super::*;
    use crate::backend::Backend;
    use crate::config::BlobsConfig;
    use crate::layout::object_key;
    use crate::marker::MARKER;
    use crate::staging::staging_path;
    use crate::store::StoreSettings;
    use crate::testing::Fixture;

    /// The same content, and an unfinished upload, in two households.
    struct World {
        f: Fixture,
        store: BlobStore,
        other: HouseholdId,
        dir: tempfile::TempDir,
    }

    impl World {
        async fn new(local: bool) -> Self {
            let f = Fixture::new().await;
            let dir = tempfile::tempdir().unwrap();
            let config = BlobsConfig::default();
            let backend = if local {
                Backend::open(&config, dir.path()).await.unwrap()
            } else {
                Backend::in_memory(config.staging_dir(dir.path()))
            };
            let other = Fixture::household(&f.db, "Other").await;
            let store = BlobStore::new(f.db.db().clone(), backend, StoreSettings::from(&config));
            let w = Self {
                f,
                store,
                other,
                dir,
            };
            for household in [w.f.household, other] {
                for key in Self::keys(household) {
                    let objects = w.store.backend().store();
                    objects.put(&key, "the same".into()).await.unwrap();
                }
                let staged = w.staged(household);
                std::fs::create_dir_all(staged.parent().unwrap()).unwrap();
                std::fs::write(staged, "half").unwrap();
            }
            w
        }

        fn keys(household: HouseholdId) -> [ObjectPath; 2] {
            let hash = BlobHash::from_bytes([7; 32]);
            let about = format!("{VERSION}/{}/household.json", household.uuid());
            [object_key(household, &hash), ObjectPath::from(about)]
        }

        fn staged(&self, household: HouseholdId) -> PathBuf {
            staging_path(self.store.backend().staging_dir(), household, Uuid::nil())
        }

        /// How many of the household's three files are there.
        async fn left(&self, household: HouseholdId) -> usize {
            let mut left = usize::from(self.staged(household).exists());
            for key in Self::keys(household) {
                left += usize::from(self.store.backend().store().head(&key).await.is_ok());
            }
            left
        }
    }

    #[tokio::test]
    async fn no_object_or_staging_file_is_left() {
        for local in [true, false] {
            let w = World::new(local).await;
            assert_eq!(w.left(w.f.household).await, 3);

            let removed = w.store.purge_household(w.f.household).await.unwrap();

            assert_eq!(removed, 3, "local: {local}");
            assert_eq!(w.left(w.f.household).await, 0);
            let id = w.f.household.uuid().to_string();
            let mut folders = vec![w.dir.path().to_owned()];
            while let Some(folder) = folders.pop() {
                for entry in std::fs::read_dir(folder).into_iter().flatten() {
                    let path = entry.unwrap().path();
                    assert!(!path.ends_with(&id), "{}", path.display());
                    folders.push(path);
                }
            }
        }
    }

    #[tokio::test]
    async fn same_content_elsewhere_stays() {
        for local in [true, false] {
            let w = World::new(local).await;
            w.store.purge_household(w.f.household).await.unwrap();
            assert_eq!(w.left(w.other).await, 3, "local: {local}");
        }
    }

    #[tokio::test]
    async fn deleting_files_twice_is_harmless() {
        for local in [true, false] {
            let w = World::new(local).await;
            w.store.purge_household(w.f.household).await.unwrap();
            let again = w.store.purge_household(w.f.household).await.unwrap();
            assert_eq!(again, 0, "local: {local}");
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn what_a_link_points_to_stays() {
        let w = World::new(true).await;
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("holiday.jpg"), "mine").unwrap();
        let folder = w.staged(w.f.household);
        let link = folder.parent().unwrap().join("link");
        std::os::unix::fs::symlink(outside.path(), link).unwrap();

        w.store.purge_household(w.f.household).await.unwrap();

        assert_eq!(w.left(w.f.household).await, 0);
        assert!(outside.path().join("holiday.jpg").exists());
    }

    #[tokio::test]
    async fn nothing_is_deleted_while_the_storage_is_away() {
        let w = World::new(true).await;
        w.store.check_storage().await.unwrap();
        let marker = ObjectPath::from(MARKER);
        w.store.backend().store().delete(&marker).await.unwrap();

        let refused = w.store.purge_household(w.f.household).await;

        assert!(
            matches!(refused, Err(BlobError::Unavailable(_))),
            "{refused:?}"
        );
        assert_eq!(w.left(w.f.household).await, 3);
    }
}
