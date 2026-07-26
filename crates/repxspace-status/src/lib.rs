use repxspace_core::{Repository, RepositorySnapshot};
use repxspace_git::{GitStatusError, inspect};
use std::{sync::Arc, time::Duration};
use tokio::{sync::Semaphore, task::JoinSet};

pub async fn inspect_all(
    repositories: Vec<Repository>,
    maximum_files: usize,
    workers: usize,
) -> Vec<(Repository, Result<RepositorySnapshot, GitStatusError>)> {
    let semaphore = Arc::new(Semaphore::new(workers.max(1)));
    let mut tasks = JoinSet::new();
    for repository in repositories {
        let semaphore = Arc::clone(&semaphore);
        tasks.spawn(async move {
            let permit = semaphore.acquire_owned().await.expect("semaphore open");
            let inspected = repository.clone();
            let result = tokio::task::spawn_blocking(move || {
                inspect(&inspected, maximum_files, Duration::from_secs(30 * 60))
            })
            .await
            .unwrap_or_else(|error| panic!("status worker failed: {error}"));
            drop(permit);
            (repository, result)
        });
    }
    let mut results = Vec::new();
    while let Some(result) = tasks.join_next().await {
        if let Ok(result) = result {
            results.push(result);
        }
    }
    results.sort_by(|left, right| left.0.path.cmp(&right.0.path));
    results
}
